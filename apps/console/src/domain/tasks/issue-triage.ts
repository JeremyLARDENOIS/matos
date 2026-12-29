import type { Schemas } from '#/api/api.client'
import { hasErrorKey } from '#/lib/api-error'

export const NO_PROJECT_REASON =
	'Aucun projet : rattache la tâche à un projet pour lancer un chantier.'
export const NO_REPOSITORY_REASON = 'Dépôt inconnu.'
export const ALREADY_IMPORTED_MESSAGE = 'Cette issue a déjà un chantier.'
export const MISSING_PERMISSION_MESSAGE =
	"Les issues GitHub n'ont pas été lues : l'application GitHub n'a pas la permission Issues en lecture."
export const UNREACHABLE_MESSAGE =
	"Les issues GitHub n'ont pas été lues : GitHub n'a pas répondu. Relance l'agent."

export type RowAction = 'plan' | 'launch'

export interface TriageRow {
	issue: number
	rank: number
	title: string
	url: string
	size: Schemas.TriageSizeResponse
	reason: string
	dependsOn: string | null
	questions: ReadonlyArray<string>
	action: RowAction
}

export function triageOf(
	steps: ReadonlyArray<Schemas.StepResponse>,
): Schemas.TriageResponse | null {
	for (let i = steps.length - 1; i >= 0; i--) {
		const triage = steps[i]?.execution?.triage
		if (triage) return triage
	}
	return null
}

export function issueContextOf(
	steps: ReadonlyArray<Schemas.StepResponse>,
): Schemas.IssueContextResponse | null {
	for (let i = steps.length - 1; i >= 0; i--) {
		const context = steps[i]?.execution?.issue_context
		if (context) return context
	}
	return null
}

export function hasTriageToShow(
	triage: Schemas.TriageResponse | null,
): triage is Schemas.TriageResponse {
	return (
		triage !== null && (triage.entries.length > 0 || triage.refused.length > 0)
	)
}

export function dependenciesLabel(
	dependsOn: ReadonlyArray<number>,
): string | null {
	if (dependsOn.length === 0) return null
	return `Dépend de ${dependsOn.map((issue) => `#${issue}`).join(', ')}`
}

export function triageRows(
	entries: ReadonlyArray<Schemas.TriageEntryResponse>,
	planProposed: boolean,
): TriageRow[] {
	return entries.map((entry) => ({
		issue: entry.issue,
		rank: entry.rank,
		title: entry.title,
		url: entry.html_url,
		size: entry.size,
		reason: entry.reason,
		dependsOn: dependenciesLabel(entry.depends_on),
		questions: entry.questions,
		action: entry.rank === 1 && planProposed ? 'plan' : 'launch',
	}))
}

export function launchBlockReason(
	projectId: string | null,
	repository: string | null,
): string | null {
	if (!projectId) return NO_PROJECT_REASON
	if (!repository) return NO_REPOSITORY_REASON
	return null
}

export function repositoryOf(
	run: Pick<Schemas.RunResponse, 'repository'> | undefined,
	cardRepositories: ReadonlyArray<string>,
): string | null {
	return run?.repository || cardRepositories[0] || null
}

export function contextBanner(
	context: Schemas.IssueContextResponse | null,
): 'missing_permission' | 'unreachable' | null {
	if (context?.status !== 'unavailable') return null
	return context.reason === 'missing_permission'
		? 'missing_permission'
		: 'unreachable'
}

export function isAlreadyImported(error: unknown): boolean {
	return hasErrorKey(error, 'issue_already_imported')
}
