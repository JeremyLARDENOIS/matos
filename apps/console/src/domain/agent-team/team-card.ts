import type { Schemas } from '#/api/api.client'
import type { TeamAgent } from '#/domain/agent-team/team-agent'

export const ACTIVITY_DAYS = 14

const DAY_MS = 86_400_000

export interface AgentActivity {
	runs: number
	costMicros: number
}

export type AgentState = 'working' | 'available' | 'paused' | 'archived'

export const STATE_LABELS: Readonly<Record<AgentState, string>> = {
	working: 'Au travail',
	available: 'Disponible',
	paused: 'En pause',
	archived: 'Archivé',
}

export function activityWindow(now: Date): { from: string; to: string } {
	return {
		from: new Date(now.getTime() - ACTIVITY_DAYS * DAY_MS).toISOString(),
		to: now.toISOString(),
	}
}

export function activityByAgent(
	rows: ReadonlyArray<Schemas.AgentSpendResponse>,
): ReadonlyMap<string, AgentActivity> {
	const byAgent = new Map<string, AgentActivity>()
	for (const row of rows) {
		if (!row.agent_id) continue
		const seen = byAgent.get(row.agent_id)
		byAgent.set(row.agent_id, {
			runs: (seen?.runs ?? 0) + row.runs,
			costMicros: (seen?.costMicros ?? 0) + row.cost_micros,
		})
	}
	return byAgent
}

export function agentState(agent: TeamAgent): AgentState {
	if (agent.archived) return 'archived'
	if (agent.paused) return 'paused'
	return agent.status === 'running' ? 'working' : 'available'
}

function count(value: number, one: string, many: string): string {
	return `${value} ${value > 1 ? many : one}`
}

/** Accès accordés à l'agent, « 2 dépôts · 1 connecteur », ou `null` s'il n'en a aucun. */
export function accessSummary(agent: TeamAgent): string | null {
	const parts = [
		...(agent.repository_grants.length > 0
			? [count(agent.repository_grants.length, 'dépôt', 'dépôts')]
			: []),
		...(agent.connector_grants.length > 0
			? [count(agent.connector_grants.length, 'connecteur', 'connecteurs')]
			: []),
	]
	return parts.length > 0 ? parts.join(' · ') : null
}

export function runsLabel(runs: number): string {
	return `${count(runs, 'exécution', 'exécutions')} · ${ACTIVITY_DAYS} j`
}

/** Décor de la tuile, stable pour un même agent : inclinaison de la carte et position du trait vertical. */
export function tileLayout(hue: number): { tilt: number; rule: number } {
	return { tilt: (hue % 13) - 6, rule: 24 + ((hue * 7) % 47) }
}
