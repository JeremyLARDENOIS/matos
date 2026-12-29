import type { Schemas } from '#/api/api.client'

export interface CardStats {
	open: number
	inProgress: number
	todo: number
	proposed: number
}

export function cardStats(
	cards: ReadonlyArray<Schemas.CardResponse>,
): CardStats {
	const count = (column: Schemas.ColumnDto) =>
		cards.filter((card) => card.column === column).length
	const todo = count('todo')
	const inProgress = count('in_progress')
	return {
		open: todo + inProgress,
		inProgress,
		todo,
		proposed: count('proposed'),
	}
}

export function activeAgentCount(
	active: ReadonlyArray<Schemas.ActiveRunResponse>,
): number {
	const names = active.flatMap((item) => item.current_step?.agent ?? [])
	return new Set(names).size
}

export type AttentionTone = 'attention' | 'danger'
export type AttentionTarget = 'runs' | 'tasks' | 'approvals'

export interface AttentionItem {
	tone: AttentionTone
	title: string
	detail: string
	action: string
	target: AttentionTarget
}

const APPROVAL_DETAILS = 2

function failureDetail(run: Schemas.RunResponse): string {
	const reason = run.failure ?? run.title ?? 'Échec sans détail'
	return run.agent ? `${run.agent.name} · ${reason}` : reason
}

export function attentionItems(
	cards: ReadonlyArray<Schemas.CardResponse>,
	runs: ReadonlyArray<Schemas.RunResponse>,
	approvals?: Schemas.ApprovalListResponse,
): ReadonlyArray<AttentionItem> {
	const items: AttentionItem[] = []
	const proposed = cards.filter((card) => card.column === 'proposed')
	const firstProposed = proposed[0]
	if (firstProposed) {
		items.push({
			tone: 'attention',
			title: `${proposed.length} ${proposed.length > 1 ? 'tâches proposées à valider' : 'tâche proposée à valider'}`,
			detail: firstProposed.title,
			action: 'Voir les tâches',
			target: 'tasks',
		})
	}
	const failed = runs.filter((run) => run.status === 'failed')
	const firstFailed = failed[0]
	if (firstFailed) {
		items.push({
			tone: 'danger',
			title: `${failed.length} ${failed.length > 1 ? 'exécutions récentes en échec' : 'exécution récente en échec'}`,
			detail: failureDetail(firstFailed),
			action: 'Voir les exécutions',
			target: 'runs',
		})
	}
	const pending = approvals?.pending ?? 0
	if (approvals && pending > 0) {
		items.push({
			tone: 'attention',
			title: `${pending} ${pending > 1 ? 'approbations en attente' : 'approbation en attente'}`,
			detail: approvals.items
				.slice(0, APPROVAL_DETAILS)
				.map((approval) => approval.title)
				.join(' · '),
			action: 'Décider',
			target: 'approvals',
		})
	}
	return items
}

export type AgentState = 'working' | 'paused' | 'idle'

export interface TeamMember {
	id: string
	name: string
	hue: number
	model: string
	state: AgentState
	doing: string
	costMicros?: number
}

function liveTitle(run: Schemas.RunResponse): string {
	return (
		run.title ?? run.transcript_title ?? run.repository ?? 'Exécution en cours'
	)
}

function idleDoing(agent: Schemas.TeamAgentResponse, rest: string): string {
	return agent.role
		? `${agent.role} · ${rest}`
		: rest.charAt(0).toUpperCase() + rest.slice(1)
}

export function teamMembers(
	agents: ReadonlyArray<Schemas.TeamAgentResponse>,
	active: ReadonlyArray<Schemas.ActiveRunResponse>,
	spend?: ReadonlyArray<Schemas.AgentSpendResponse>,
): ReadonlyArray<TeamMember> {
	const live = new Map<string, Schemas.RunResponse>()
	for (const item of active) {
		const name = item.current_step?.agent
		if (name && !live.has(name)) live.set(name, item.run)
	}
	const costs = new Map(
		(spend ?? []).flatMap((row) =>
			row.agent_id ? [[row.agent_id, row.cost_micros] as const] : [],
		),
	)
	const members = agents.map((agent): TeamMember => {
		const run = live.get(agent.name)
		const state: AgentState =
			run || agent.status === 'running'
				? 'working'
				: agent.paused
					? 'paused'
					: 'idle'
		return {
			id: agent.id,
			name: agent.name,
			hue: agent.hue,
			model: agent.model,
			state,
			doing: run
				? liveTitle(run)
				: state === 'working'
					? idleDoing(agent, 'au travail')
					: idleDoing(
							agent,
							state === 'paused' ? 'en pause' : 'attend une mission',
						),
			costMicros: spend ? (costs.get(agent.id) ?? 0) : undefined,
		}
	})
	return [
		...members.filter((m) => m.state === 'working'),
		...members.filter((m) => m.state !== 'working'),
	]
}
