import type { Schemas } from '#/api/api.client'
import type { SevTone } from '#/domain/audit/ui/sev'
import { formatDateTimeShort } from '#/lib/format'

export type Approval = Schemas.ApprovalResponse
export type ApprovalStatus = Schemas.ApprovalStatusDto
export type DecidedApproval = Schemas.DecideApprovalResponse
export type Decision = 'approve' | 'reject'
export type OnApprove = Schemas.OnApproveDto
export type Envelope = Schemas.EnvelopeResponse
export type EnvelopeStatus = Schemas.EnvelopeStatusDto

/** Ce qui suit une approbation, après « Si tu approuves ». */
export const ON_APPROVE_EFFECT: Record<OnApprove, string> = {
	resume_run: 'le run reprend.',
	apply_plan:
		"l'agent applique le plan sur une branche et ouvre une pull request en brouillon.",
	open_issues: 'les issues sont ouvertes sur GitHub.',
	record_only: 'la décision est seulement enregistrée.',
}

/** « Expire dans 47 min », « Expire dans 5 h », puis la date au-delà d'un jour. */
export function expiryLabel(iso: string, now: number = Date.now()): string {
	const minutes = Math.ceil((Date.parse(iso) - now) / 60_000)
	if (Number.isNaN(minutes)) return `Expire le ${iso}`
	if (minutes < 60) return `Expire dans ${Math.max(1, minutes)} min`
	if (minutes < 24 * 60) return `Expire dans ${Math.floor(minutes / 60)} h`
	return `Expire le ${formatWhen(iso)}`
}

const DECIDED_WINDOW_DAYS = 7

/** Le moment où la demande a cessé d'attendre : sa décision, sinon son expiration. */
export function closedAt(approval: Approval): string {
	return approval.decided_at ?? approval.expires_at
}

/** Les demandes closes ces 7 derniers jours, les plus récentes d'abord. */
export function recentlyDecided(
	approvals: ReadonlyArray<Approval>,
	now: number = Date.now(),
): Approval[] {
	const since = now - DECIDED_WINDOW_DAYS * 24 * 60 * 60 * 1000
	return approvals
		.filter((a) => a.status !== 'pending' || isExpiredApproval(a, now))
		.filter((a) => {
			const at = Date.parse(closedAt(a))
			return !Number.isNaN(at) && at >= since && at <= now
		})
		.sort((a, b) => Date.parse(closedAt(b)) - Date.parse(closedAt(a)))
}

export function isExpiredApproval(
	approval: Pick<Approval, 'status' | 'expires_at'>,
	now: number = Date.now(),
): boolean {
	if (approval.status === 'expired') return true
	if (approval.status !== 'pending') return false
	const at = Date.parse(approval.expires_at)
	return !Number.isNaN(at) && at <= now
}

export interface AuthorizeTarget {
	agentId: string
	tool: string
}

/** L'agent et l'outil d'un appel d'outil en attente ; `null` si l'un manque. */
export function authorizeTarget(
	approval: Approval,
	now: number = Date.now(),
): AuthorizeTarget | null {
	if (approval.status !== 'pending' || isExpiredApproval(approval, now))
		return null
	const call = toolCallOf(approval)
	const agentId = approval.requested_by_agent_id
	if (!call || !agentId || call.tool.trim() === '') return null
	return { agentId, tool: call.tool }
}

export const DEFAULT_ENVELOPE_CALLS = 5
export const MAX_ENVELOPE_CALLS = 100

export const ENVELOPE_DURATIONS: ReadonlyArray<{
	minutes: number
	label: string
}> = [
	{ minutes: 60, label: '1 h' },
	{ minutes: 240, label: '4 h' },
	{ minutes: 1440, label: '24 h' },
]

export const DEFAULT_ENVELOPE_MINUTES = 240

/** Le nombre d'appels saisi s'il est entier entre 1 et 100, sinon `null`. */
export function parseEnvelopeCalls(text: string): number | null {
	if (!/^\d+$/.test(text.trim())) return null
	const value = Number(text)
	return value >= 1 && value <= MAX_ENVELOPE_CALLS ? value : null
}

export const ENVELOPE_STATUS_LABEL: Record<EnvelopeStatus, string> = {
	active: 'Active',
	exhausted: 'Épuisée',
	expired: 'Expirée',
	revoked: 'Révoquée',
}

export const ENVELOPE_STATUS_TONE: Record<EnvelopeStatus, SevTone> = {
	active: 'ok',
	exhausted: 'info',
	expired: 'info',
	revoked: 'crit',
}

export function describeEnvelopeError(error: unknown): string {
	const status = (error as { status?: number } | null)?.status
	if (status === 403)
		return 'Tu ne peux gérer que tes propres pré-approbations, sauf si tu es administrateur.'
	if (status === 404) return "Cet agent n'existe plus."
	if (status === 422)
		return 'Pré-approbation refusée : un outil est un nom exact ou un préfixe terminé par « * » (jamais « * » seul), de 1 à 20 outils, de 1 à 100 appels.'
	return 'La pré-approbation a échoué. Réessaie.'
}

export function describeRevokeError(error: unknown): string {
	const status = (error as { status?: number } | null)?.status
	if (status === 403)
		return 'Seul le membre concerné ou un administrateur peut révoquer cette pré-approbation.'
	return 'La révocation a échoué. Réessaie.'
}

export const STATUS_LABEL: Record<ApprovalStatus, string> = {
	pending: 'En attente',
	approved: 'Approuvée',
	rejected: 'Refusée',
	expired: 'Expirée',
}

export const STATUS_TONE: Record<ApprovalStatus, SevTone> = {
	pending: 'warn',
	approved: 'ok',
	rejected: 'crit',
	expired: 'info',
}

export const KIND_LABEL: Record<Schemas.ApprovalKindDto, string> = {
	tool_call: "Appel d'outil",
	agent_action: "Action d'agent",
	repository_change: 'Plan à appliquer',
	issue_proposal: 'Issues à ouvrir',
}

export interface ToolCall {
	tool: string
	arguments: unknown
}

/** Le détail d'un `tool_call` est `{ tool, arguments }` ; `null` sinon. */
export function toolCallOf(approval: Approval): ToolCall | null {
	if (approval.kind !== 'tool_call') return null
	const { tool, arguments: args } = approval.detail
	if (typeof tool !== 'string') return null
	return { tool, arguments: args ?? {} }
}

export interface PlannedChange {
	repository: string
	baseBranch: string
	plan: string
	truncated: boolean
}

/** Le détail d'un `repository_change` : le dépôt, la branche et le plan. */
export function planOf(approval: Approval): PlannedChange | null {
	if (approval.kind !== 'repository_change') return null
	const { repository, base_branch, plan, truncated } = approval.detail
	if (
		typeof repository !== 'string' ||
		typeof base_branch !== 'string' ||
		typeof plan !== 'string'
	)
		return null
	return {
		repository,
		baseBranch: base_branch,
		plan,
		truncated: truncated === true,
	}
}

export interface ProposedIssue {
	repository: string
	title: string
}

export function issuesOf(approval: Approval): ProposedIssue[] | null {
	if (approval.kind !== 'issue_proposal') return null
	const { issues } = approval.detail
	if (!Array.isArray(issues)) return null
	const read: ProposedIssue[] = []
	for (const issue of issues) {
		if (
			typeof issue !== 'object' ||
			issue === null ||
			typeof issue.repository !== 'string' ||
			typeof issue.title !== 'string'
		)
			return null
		read.push({ repository: issue.repository, title: issue.title })
	}
	return read
}

export function prettyJson(value: unknown): string {
	return JSON.stringify(value, null, 2) ?? String(value)
}

export function formatWhen(iso: string): string {
	const date = new Date(iso)
	if (Number.isNaN(date.getTime())) return iso
	return formatDateTimeShort(date)
}

export function describeDecideError(error: unknown): string {
	const status = (error as { status?: number } | null)?.status
	if (status === 409)
		return "Cette demande n'est plus en attente : elle a expiré ou a déjà été traitée. La liste est à jour."
	if (status === 403)
		return "Seuls le membre qui a lancé l'exécution et les administrateurs peuvent décider de cette demande."
	if (status === 404) return "Cette demande n'existe plus."
	return 'La décision a échoué. Réessaie.'
}

export interface DecisionOutcome {
	tone: 'success' | 'info'
	message: string
	/** La tâche concernée, pour un lien ; `null` sans carte. */
	cardId: string | null
}

/** Ce que la console dit après une décision, relance comprise. */
export function decisionOutcome(
	decision: Decision,
	decided: Pick<
		DecidedApproval,
		'kind' | 'card_id' | 'resumed_run_id' | 'resume_error'
	>,
): DecisionOutcome {
	const cardId = decided.card_id ?? null
	const onCard =
		(decided.kind === 'tool_call' || decided.kind === 'repository_change') &&
		cardId !== null
	const plan = decided.kind === 'repository_change'
	if (decided.kind === 'issue_proposal') {
		return decision === 'reject'
			? {
					tone: 'success',
					message: "Issues refusées. Aucune n'a été ouverte.",
					cardId,
				}
			: {
					tone: 'success',
					message: 'Issues approuvées. Le résultat est noté sur la tâche.',
					cardId,
				}
	}
	if (decision === 'reject') {
		if (plan)
			return {
				tone: 'success',
				message:
					"Plan refusé. Le refus est noté sur la tâche : réponds-y pour que l'agent en propose un autre.",
				cardId,
			}
		return onCard
			? {
					tone: 'success',
					message: 'Demande refusée. Le refus est noté sur la tâche.',
					cardId,
				}
			: { tone: 'success', message: 'Demande refusée.', cardId }
	}
	if (decided.resumed_run_id) {
		return {
			tone: 'success',
			message: plan
				? "Plan appliqué : l'agent travaille sur une branche et ouvrira une pull request en brouillon."
				: 'Exécution relancée.',
			cardId,
		}
	}
	if (decided.resume_error) {
		return {
			tone: 'info',
			message: plan
				? `Plan approuvé, mais l'agent n'a pas été lancé : ${decided.resume_error}`
				: `Approbation accordée, mais l'exécution n'a pas été relancée : ${decided.resume_error}`,
			cardId,
		}
	}
	return { tone: 'success', message: 'Approbation accordée.', cardId }
}
