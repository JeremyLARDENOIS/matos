import type { Schemas } from '#/api/api.client'

export type GithubEvent = Schemas.GithubEventDto
export type GithubTriggerDto = Schemas.GithubTriggerDto

export const DEFAULT_COMMAND = '/matos'
export const LABEL_MAX = 50
export const COMMAND_MAX = 32
export const BRANCH_MAX = 255
export const REPOSITORIES_MAX = 50

export const GITHUB_EVENT_OPTIONS: ReadonlyArray<{
	value: GithubEvent
	label: string
}> = [
	{ value: 'pull_request_opened', label: 'PR ouverte ou prête pour review' },
	{ value: 'issue_opened', label: 'Issue créée' },
	{ value: 'labeled', label: 'Label ajouté' },
	{ value: 'mention', label: 'Commande dans un commentaire' },
]

export const githubEventLabel = (event: GithubEvent): string =>
	GITHUB_EVENT_OPTIONS.find((o) => o.value === event)?.label ?? event

export interface GithubDraft {
	event: GithubEvent
	label: string
	command: string
	repositories: string[]
	baseBranch: string
	skipDrafts: boolean
	reply: boolean
}

export const defaultGithubDraft = (): GithubDraft => ({
	event: 'pull_request_opened',
	label: '',
	command: DEFAULT_COMMAND,
	repositories: [],
	baseBranch: '',
	skipDrafts: true,
	reply: true,
})

export function githubDraftOf(
	dto: GithubTriggerDto | null | undefined,
): GithubDraft {
	const base = defaultGithubDraft()
	if (!dto) return base
	return {
		event: dto.event,
		label: dto.label ?? '',
		command: dto.command ?? DEFAULT_COMMAND,
		repositories: [...(dto.repositories ?? [])],
		baseBranch: dto.base_branch ?? '',
		skipDrafts: dto.skip_drafts ?? base.skipDrafts,
		reply: dto.reply ?? base.reply,
	}
}

/** Le label filtre une PR ou une issue ; il est le déclencheur d'un `labeled`. */
export const takesLabel = (event: GithubEvent): boolean => event !== 'mention'

/** La branche et les brouillons ne concernent que les pull requests. */
export const takesPullRequestFilters = (event: GithubEvent): boolean =>
	event !== 'issue_opened'

/** Message d'erreur du formulaire, ou `null` si le brouillon est valide. */
export function githubError(draft: GithubDraft): string | null {
	const label = draft.label.trim()
	if (draft.event === 'labeled' && !label)
		return 'Indique le label qui lance la routine.'
	if (takesLabel(draft.event) && label.length > LABEL_MAX)
		return `Le label ne doit pas dépasser ${LABEL_MAX} caractères.`
	if (draft.event === 'mention') {
		const command = draft.command.trim()
		if (
			!command.startsWith('/') ||
			command.length < 2 ||
			command.length > COMMAND_MAX ||
			/\s/.test(command)
		)
			return `La commande commence par / et fait 2 à ${COMMAND_MAX} caractères, sans espace.`
	}
	if (draft.repositories.length > REPOSITORIES_MAX)
		return `Choisis ${REPOSITORIES_MAX} dépôts au plus.`
	if (draft.baseBranch.trim().length > BRANCH_MAX)
		return `La branche ne doit pas dépasser ${BRANCH_MAX} caractères.`
	return null
}

export function githubDto(draft: GithubDraft): GithubTriggerDto {
	const label = draft.label.trim()
	const branch = draft.baseBranch.trim()
	const pullRequests = takesPullRequestFilters(draft.event)
	return {
		event: draft.event,
		label: takesLabel(draft.event) && label ? label : null,
		command: draft.event === 'mention' ? draft.command.trim() : null,
		repositories: draft.repositories,
		base_branch: pullRequests && branch ? branch : null,
		skip_drafts: pullRequests ? draft.skipDrafts : true,
		reply: draft.reply,
	}
}

/** Résumé d'une ligne : l'événement, puis son filtre principal. */
export function githubText(dto: GithubTriggerDto): string {
	switch (dto.event) {
		case 'labeled':
			return `Label « ${dto.label ?? ''} »`
		case 'mention':
			return `Commande ${dto.command ?? DEFAULT_COMMAND}`
		default: {
			const base = githubEventLabel(dto.event)
			return dto.label ? `${base} · « ${dto.label} »` : base
		}
	}
}

export function repositoriesText(dto: GithubTriggerDto): string {
	const names = dto.repositories ?? []
	return names.length > 0
		? names.join(', ')
		: "Tous les dépôts autorisés pour l'agent"
}

export function toggleRepository(
	selected: ReadonlyArray<string>,
	name: string,
): string[] {
	const lower = name.toLowerCase()
	return selected.some((n) => n.toLowerCase() === lower)
		? selected.filter((n) => n.toLowerCase() !== lower)
		: [...selected, name]
}

/** Lien GitHub d'un sujet `owner/repo#12` ; GitHub redirige une PR depuis `/issues/`. */
export function subjectUrl(subject: string): string | null {
	const match = /^([\w.-]+)\/([\w.-]+)#(\d+)$/.exec(subject)
	if (!match) return null
	return `https://github.com/${match[1]}/${match[2]}/issues/${match[3]}`
}

/** URL à saisir dans les réglages de l'App ; une API servie à la même origine que la console prend l'origine. */
export function githubWebhookUrl(apiUrl: string, origin: string): string {
	const base = (apiUrl || origin).replace(/\/+$/, '')
	return `${base}/api/v1/github/webhook`
}
