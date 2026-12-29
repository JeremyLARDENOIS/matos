import type { Schemas } from '#/api/api.client'
import type { RepositoriesState } from '#/domain/integrations/hooks/use-github'
import { MAX_EXTRA_REPOSITORIES } from '#/domain/tasks/run-agent'

export const MAX_REPOSITORIES = 1 + MAX_EXTRA_REPOSITORIES

export interface RepositoryGroup {
	label: string
	names: ReadonlyArray<string>
}

export interface RepositoryOffer {
	kind: RepositoriesState['kind']
	groups: ReadonlyArray<RepositoryGroup>
	/** Ce que l'agent atteint selon le choix en cours. */
	hint: string
}

type OfferedAgent = Pick<
	Schemas.TeamAgentResponse,
	'name' | 'repository_grants' | 'connector_grants' | 'config'
>

export const sameRepository = (left: string, right: string) =>
	left.toLowerCase() === right.toLowerCase()

const includes = (names: ReadonlyArray<string>, name: string) =>
	names.some((other) => sameRepository(other, name))

const canDelegate = (agent: OfferedAgent) =>
	(agent.config as { canDeleg?: unknown } | null)?.canDeleg === true

function defaultHint(agent: OfferedAgent | undefined): string {
	if (!agent)
		return "Sans choix, l'agent retenu travaille sur ses dépôts autorisés."
	const granted = agent.repository_grants.length
	if (granted === 0) return `Sans choix, ${agent.name} n'accède à aucun dépôt.`
	if (canDelegate(agent) || agent.connector_grants.length > 0)
		return `Sans choix, ${agent.name} travaille avec ses connecteurs, sans dépôt.`
	if (granted > MAX_REPOSITORIES)
		return `Sans choix, ${agent.name} n'accède à aucun dépôt : ${granted} sont autorisés, une tâche en prend ${MAX_REPOSITORIES}.`
	return `Sans choix, ${agent.name} travaille sur ses dépôts autorisés.`
}

function chosenHint(agent: OfferedAgent | undefined): string {
	const scope = `Choix valable pour cette tâche seulement, ${MAX_REPOSITORIES} dépôts maximum.`
	return agent && agent.connector_grants.length > 0 && !canDelegate(agent)
		? `${scope} ${agent.name} y travaille sans ses connecteurs.`
		: scope
}

function reachableNames(state: RepositoriesState): string[] {
	return state.kind === 'ready'
		? state.repositories
				.map((repository) => repository.full_name)
				.sort((a, b) => a.localeCompare(b, 'fr', { sensitivity: 'base' }))
		: []
}

/** Les dépôts d'une conversation : les tâches que le Capitaine y propose les reçoivent. */
export function conversationOffer(
	state: RepositoriesState,
	chosen: ReadonlyArray<string>,
): RepositoryOffer {
	const names = reachableNames(state)
	const lost = chosen.filter((name) => !includes(names, name))
	return {
		kind: state.kind,
		groups: [
			{ label: 'Dépôts accessibles', names: [...lost, ...names] },
		].filter((group) => group.names.length > 0),
		hint:
			chosen.length > 0
				? `Les tâches proposées ici recevront ces dépôts, ${MAX_REPOSITORIES} maximum.`
				: 'Sans choix, chaque agent travaille sur ses dépôts autorisés.',
	}
}

/**
 * Les dépôts qu'une personne peut donner à une tâche : ceux que l'agent a déjà,
 * puis tous ceux que l'installation GitHub atteint. Une sous-tâche créée par un
 * agent reste limitée aux premiers.
 */
export function repositoryOffer({
	state,
	agent,
	chosen,
	restricted = false,
}: {
	state: RepositoriesState
	agent?: OfferedAgent
	chosen: ReadonlyArray<string>
	restricted?: boolean
}): RepositoryOffer {
	const reachable = reachableNames(state)
	const grants = agent?.repository_grants ?? []
	const granted =
		state.kind === 'ready'
			? grants.filter((name) => includes(reachable, name))
			: grants
	const others = restricted
		? chosen.filter((name) => !includes(granted, name))
		: reachable.filter((name) => !includes(granted, name))
	const groups = [
		{ label: `Autorisés pour ${agent?.name}`, names: granted },
		{
			label: granted.length > 0 ? 'Autres dépôts' : 'Dépôts accessibles',
			names: others,
		},
	].filter((group) => group.names.length > 0)
	return {
		kind: state.kind,
		groups,
		hint: restricted
			? "Sous-tâche créée par un agent : elle reste sur les dépôts autorisés de l'agent."
			: chosen.length > 0
				? chosenHint(agent)
				: defaultHint(agent),
	}
}
