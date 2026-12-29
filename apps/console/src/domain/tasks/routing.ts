import type { Schemas } from '#/api/api.client'

export const AUTO = 'auto'

type TeamAgent = Pick<Schemas.TeamAgentResponse, 'id' | 'generalist' | 'paused'>

/** Les agents que le Routeur peut choisir : spécialisés et pas en pause. */
export function usableSpecialists<A extends TeamAgent>(
	agents: ReadonlyArray<A>,
): A[] {
	return agents.filter((agent) => !agent.generalist && !agent.paused)
}

/**
 * Le choix préselectionné du Composer : l'agent demandé, sinon « Automatique »
 * dès deux agents spécialisés utilisables, sinon l'agent par défaut ou le seul.
 */
export function initialChoice(
	agents: ReadonlyArray<TeamAgent>,
	requested: string | undefined,
	defaultAgent: string | undefined,
): string {
	if (requested) return requested
	const usable = usableSpecialists(agents)
	if (usable.length >= 2) return AUTO
	return defaultAgent ?? usable[0]?.id ?? ''
}

export const FALLBACK_LABEL: Record<Schemas.FallbackCauseDto, string> = {
	no_router: "aucun modèle n'est choisi pour le Routeur",
	no_candidates: 'aucun agent spécialisé ne peut la prendre',
	budget_spent: 'le budget du mois est épuisé',
	provider_error: "le Routeur n'a pas répondu",
	invalid_answer: 'le Routeur a proposé un agent hors liste',
	no_match: 'aucun agent spécialisé ne convient',
}

export interface RoutingLine {
	agentId: string
	detail: string
}

/** Ce que le fil dit du routage : l'agent qui a la tâche et pourquoi. */
export function routingLine(
	routing: Schemas.RoutingResponse,
	nameOf: (agentId: string) => string,
): RoutingLine {
	if (routing.changed_to_agent_id) {
		return {
			agentId: routing.changed_to_agent_id,
			detail: `le routage avait proposé ${nameOf(routing.agent_id)}`,
		}
	}
	if (routing.fallback) {
		return {
			agentId: routing.agent_id,
			detail: FALLBACK_LABEL[routing.fallback],
		}
	}
	return { agentId: routing.agent_id, detail: routing.reason ?? '' }
}

export function changeAgentError(error: unknown): string {
	const { status, code } =
		(error as { status?: number; code?: string } | null) ?? {}
	if (status === 403)
		return 'Seule la personne qui a lancé le run ou un admin peut le changer.'
	if (code === 'agent_paused') return 'Cet agent est en pause.'
	if (code === 'agent_archived') return 'Cet agent est archivé.'
	return "Le changement d'agent a échoué. Réessaie."
}
