import type { Schemas } from '#/api/api.client'
import type { TaskStatus } from '#/domain/tasks/model'
import type { IconStatus } from '#/domain/tasks/ui/status-icon'

export type RunStatus = Schemas.RunStatusResponse

export const RUN_STATUS_LABEL: Record<RunStatus, string> = {
	queued: 'En file d’attente',
	running: 'En cours',
	paused: 'En pause',
	succeeded: 'Terminée',
	failed: 'Échec',
	cancelled: 'Annulée',
}

export const RUN_POLL_MS = 2000

export function isActiveRun(status: RunStatus): boolean {
	return status === 'queued' || status === 'running' || status === 'paused'
}

export function runStatusLabel(
	status: RunStatus,
	pausedReason?: string | null,
): string {
	return status === 'paused' && pausedReason === 'budget'
		? 'En pause : budget atteint'
		: RUN_STATUS_LABEL[status]
}

/**
 * Un agent assigné suffit : il travaille avec ses connecteurs MCP ou sur l'un
 * de ses dépôts GitHub. Le serveur refuse un agent qui n'a ni l'un ni l'autre.
 */
export function canRunAgent(column: string, hasAgent: boolean): boolean {
	return hasAgent && column !== 'done' && column !== 'rejected'
}

export type RunTarget = 'connectors' | 'repository'

export interface RunPlan {
	target: RunTarget
	repository: string
	baseBranch: string
	allowWrites: boolean
	extraRepositories: ReadonlyArray<string>
}

export const MAX_EXTRA_REPOSITORIES = 4

export const TOO_MANY_REPOSITORIES =
	'Trop de dépôts : 4 dépôts supplémentaires au plus, sans doublon.'

export function extraCandidates(
	grants: ReadonlyArray<string>,
	primary: string,
): ReadonlyArray<string> {
	return grants.filter((grant) => grant !== primary)
}

export function toggleExtra(
	extras: ReadonlyArray<string>,
	name: string,
	checked: boolean,
): ReadonlyArray<string> {
	if (!checked) return extras.filter((extra) => extra !== name)
	if (extras.includes(name) || extras.length >= MAX_EXTRA_REPOSITORIES) {
		return extras
	}
	return [...extras, name]
}

export function withoutPrimary(
	extras: ReadonlyArray<string>,
	primary: string,
): ReadonlyArray<string> {
	return extras.filter((extra) => extra !== primary)
}

/** Le dépôt accordé que le titre ou la description de la tâche nomme, s'il y en a un. */
export function mentionedRepository(
	grants: ReadonlyArray<string>,
	text: string,
): string | undefined {
	const haystack = text.toLowerCase()
	return [...grants]
		.sort((a, b) => b.length - a.length)
		.find((grant) => {
			const needle = grant.toLowerCase()
			let at = haystack.indexOf(needle)
			while (at !== -1) {
				const before = haystack[at - 1]
				const end = at + needle.length
				const after = haystack[end] === '.' ? haystack[end + 1] : haystack[end]
				if (!isNameChar(before) && !isNameChar(after)) return true
				at = haystack.indexOf(needle, at + 1)
			}
			return false
		})
}

function isNameChar(char: string | undefined): boolean {
	return char !== undefined && /[a-z0-9_.-]/.test(char)
}

export function initialRunPlan(
	grants: ReadonlyArray<string>,
	hasConnectors: boolean,
	text: string,
): RunPlan {
	const mentioned = mentionedRepository(grants, text)
	const target: RunTarget =
		grants.length > 0 && (mentioned !== undefined || !hasConnectors)
			? 'repository'
			: 'connectors'
	return {
		...withPrimary(
			{
				target,
				repository: '',
				baseBranch: '',
				allowWrites: false,
				extraRepositories: [],
			},
			mentioned ?? grants[0] ?? '',
			grants,
		),
		target,
	}
}

/** Le plan sur un dépôt autorisé, avec les autres dépôts de l'agent s'ils tiennent dans un run. */
export function withPrimary(
	plan: RunPlan,
	repository: string,
	grants: ReadonlyArray<string>,
): RunPlan {
	const others = extraCandidates(grants, repository)
	return {
		...plan,
		target: 'repository',
		repository,
		extraRepositories: others.length <= MAX_EXTRA_REPOSITORIES ? others : [],
	}
}

export function runRequest(
	plan: RunPlan,
	version: number,
): Schemas.RunAgentRequest {
	if (plan.target === 'connectors' || plan.repository === '') {
		return { expected_version: version, allow_writes: plan.allowWrites }
	}
	const baseBranch = plan.baseBranch.trim()
	const extras = withoutPrimary(plan.extraRepositories, plan.repository)
	return {
		expected_version: version,
		allow_writes: plan.allowWrites,
		repository: plan.repository,
		...(baseBranch ? { base_branch: baseBranch } : {}),
		...(extras.length > 0 ? { extra_repositories: [...extras] } : {}),
	}
}

export function writesHint(plan: RunPlan): string {
	if (plan.target === 'connectors') {
		return 'Les écritures modifient les données du service connecté.'
	}
	return plan.allowWrites
		? "L'agent pousse une branche et ouvre une PR brouillon."
		: "Audit en lecture seule : l'agent lit le code et produit un rapport."
}

export type RunErrorKind =
	'not_connected' | 'no_provider' | 'github' | 'agent_repositories' | 'message'

export interface RunErrorInfo {
	kind: RunErrorKind
	message: string
	stale: boolean
}

function fieldOf(error: unknown): {
	status?: number
	code?: string
	message?: string
} {
	return (error ?? {}) as { status?: number; code?: string; message?: string }
}

/** Le serveur range la raison dans `code` ou, pour un conflit générique, dans `message`. */
function keyed(
	code: string | undefined,
	message: string | undefined,
	key: string,
): boolean {
	return code === key || message === key
}

function reasonOf(message: string | undefined): string | undefined {
	if (!message) return undefined
	const at = message.indexOf(': ')
	const reason = at === -1 ? message : message.slice(at + 2)
	return reason.trim() || undefined
}

export const WRITES_REFUSED =
	"Cet agent n'a pas le droit d'écrire sans validation : son autonomie est « Sur validation » ou « Lecture seule ». Relance sans les écritures, ou demande à un administrateur de passer l'agent en « Autonome » (onglet Permissions de l'agent)."

const REFUSAL_STATUS: Readonly<Record<string, number>> = {
	not_connected: 409,
	no_provider: 409,
	provider_not_usable: 409,
	github_not_connected: 409,
	executor_disabled: 409,
	agent_identity_not_active: 409,
	budget_spent: 409,
	card_without_agent: 422,
	agent_archived: 422,
	agent_paused: 422,
	agent_without_connector: 422,
	repository_not_granted: 422,
	too_many_repositories: 422,
	agent_read_only: 422,
}

/** Ce que la personne lit pour un refus de lancement connu ; `undefined` sinon. */
export function describeRefusal(
	code: string | null | undefined,
	message?: string | null,
): string | undefined {
	const status = code ? REFUSAL_STATUS[code] : undefined
	if (!status) return undefined
	return describeRunError({ status, code, message: message ?? undefined })
		.message
}

export function describeRunError(
	error: unknown,
	options: { allowWrites?: boolean } = {},
): RunErrorInfo {
	const { status, code, message } = fieldOf(error)
	const is = (key: string) => keyed(code, message, key)
	const info = (
		text: string,
		stale = false,
		kind: RunErrorKind = 'message',
	): RunErrorInfo => ({ kind, message: text, stale })
	if (status === 409) {
		if (is('not_connected')) {
			return info(
				"Un connecteur de l'agent n'est pas connecté.",
				false,
				'not_connected',
			)
		}
		if (is('no_provider')) {
			return info(
				'Aucun fournisseur LLM connecté. Connectez-en un pour lancer cet agent.',
				false,
				'no_provider',
			)
		}
		if (is('provider_not_usable')) {
			return info(
				message && message !== 'provider_not_usable'
					? message
					: "Le fournisseur de l'agent n'est pas utilisable : choisis-en un autre dans son onglet Runtime.",
			)
		}
		if (is('github_not_connected')) {
			return info(
				"GitHub n'est pas connecté à l'organisation : connecte-le avant de lancer l'agent sur un dépôt.",
				false,
				'github',
			)
		}
		if (is('executor_disabled')) {
			const reason = reasonOf(message)
			return info(
				`Les exécutions sur un dépôt sont désactivées sur ce serveur${reason ? ` : ${reason}` : ''}.`,
			)
		}
		if (is('agent_identity_not_active')) {
			return info(
				"L'identité FerrisKey de l'agent n'est pas encore prête : réessaie dans une minute.",
			)
		}
		if (is('budget_spent')) {
			return info(
				"Le budget mensuel de l'organisation ou de cet agent est épuisé : un administrateur peut le relever dans l'audit.",
			)
		}
		if (is('execution_already_active')) {
			return info('Une exécution est déjà en cours pour cette tâche.')
		}
		return info('Cette tâche a changé entre-temps. Réessaie.', true)
	}
	if (status === 422) {
		switch (code) {
			case 'card_without_agent':
				return info("Cette tâche n'a pas d'agent assigné.")
			case 'agent_archived':
				return info("L'agent assigné est archivé : assigne-en un autre.")
			case 'agent_paused':
				return info(
					"L'agent assigné est en pause : reprends-le depuis l'équipe avant de le lancer.",
				)
			case 'agent_without_connector':
				return info(
					"L'agent n'a aucun connecteur autorisé : accorde-lui en un, ou choisis un de ses dépôts GitHub.",
					false,
					'agent_repositories',
				)
			case 'repository_not_granted':
				return info(
					"L'agent n'a pas accès à ce dépôt : ajoute-le à ses dépôts GitHub.",
					false,
					'agent_repositories',
				)
			case 'too_many_repositories':
				return info(TOO_MANY_REPOSITORIES)
			case 'agent_read_only':
				return info(
					"L'agent est plafonné à la lecture seule : il n'écrit rien, même avec une validation.",
				)
			case 'invalid':
				return info(
					'Le dépôt ou la branche de base est invalide : vérifie le nom de la branche.',
				)
			default:
				return info("Cette tâche ne peut pas être exécutée par l'agent.")
		}
	}
	if (status === 403) {
		if (is('repository_not_allowed')) {
			return info(
				"L'application GitHub n'a pas accès à ce dépôt : ajoute-le à l'installation sur GitHub.",
				false,
				'github',
			)
		}
		if (options.allowWrites) return info(WRITES_REFUSED)
		return info("Tu n'as pas le droit d'exécuter cet agent.")
	}
	return info("Le lancement de l'agent a échoué. Réessaie.")
}

/**
 * Le rond d'une tâche : le dernier run dit où elle en est (en cours, en file,
 * en échec, arrêté). Une carte close, ou dont le run a réussi, garde son statut.
 */
export function runIconStatus(
	card: TaskStatus,
	latest: { status: RunStatus } | undefined,
): IconStatus {
	if (!latest) return card
	switch (latest.status) {
		case 'running':
			return 'progress'
		case 'queued':
			return 'queued'
		case 'paused':
			return 'stopped'
		case 'succeeded':
			return card
		case 'failed':
			return card === 'done' || card === 'cancelled' ? card : 'failed'
		case 'cancelled':
			return card === 'done' ? card : 'stopped'
	}
}
