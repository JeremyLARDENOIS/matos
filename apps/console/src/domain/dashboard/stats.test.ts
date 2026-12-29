import { describe, expect, it } from 'vitest'
import type { Schemas } from '#/api/api.client'
import {
	activeAgentCount,
	attentionItems,
	cardStats,
	teamMembers,
} from '#/domain/dashboard/stats'
import { teamAgent } from '#/test-utils/team-agents'

const card = (
	id: string,
	column: Schemas.ColumnDto,
	updated_at = '2026-11-18T10:00:00Z',
) => ({ id, column, updated_at, title: `Carte ${id}` }) as Schemas.CardResponse

const run = (status: Schemas.RunStatusResponse, failure?: string) =>
	({ id: status, status, failure }) as Schemas.RunResponse

describe('cardStats', () => {
	it('counts open, in progress and proposed cards', () => {
		const stats = cardStats([
			card('1', 'todo'),
			card('2', 'in_progress'),
			card('3', 'proposed'),
			card('4', 'done'),
			card('5', 'rejected'),
		])
		expect(stats).toEqual({ open: 2, inProgress: 1, todo: 1, proposed: 1 })
	})

	it('is all zero without cards', () => {
		expect(cardStats([])).toEqual({
			open: 0,
			inProgress: 0,
			todo: 0,
			proposed: 0,
		})
	})
})

describe('activeAgentCount', () => {
	it('counts distinct agents of the running steps', () => {
		const item = (agent?: string) =>
			({ current_step: agent ? { agent } : null }) as Schemas.ActiveRunResponse
		expect(activeAgentCount([item('a'), item('a'), item('b'), item()])).toBe(2)
	})
})

describe('attentionItems', () => {
	it('lists proposed cards, failed runs then pending approvals', () => {
		const items = attentionItems(
			[card('1', 'proposed'), card('2', 'proposed')],
			[
				{
					...run('failed', 'boom'),
					agent: { id: 'a', name: 'Exécutant' },
				},
				run('succeeded'),
			],
			{
				pending: 3,
				items: [
					{ title: 'Ouvrir la PR' },
					{ title: 'Fusionner la PR' },
					{ title: 'Supprimer la branche' },
				] as Schemas.ApprovalResponse[],
			},
		)
		expect(items.map((i) => i.target)).toEqual(['tasks', 'runs', 'approvals'])
		expect(items.map((i) => i.tone)).toEqual([
			'attention',
			'danger',
			'attention',
		])
		expect(items[0]?.title).toBe('2 tâches proposées à valider')
		expect(items[0]?.detail).toBe('Carte 1')
		expect(items[1]?.detail).toBe('Exécutant · boom')
		expect(items[2]?.title).toBe('3 approbations en attente')
		expect(items[2]?.detail).toBe('Ouvrir la PR · Fusionner la PR')
		expect(items[2]?.action).toBe('Décider')
	})

	it('is empty when nothing needs attention', () => {
		expect(
			attentionItems([card('1', 'todo')], [run('succeeded')], {
				pending: 0,
				items: [],
			}),
		).toEqual([])
	})
})

describe('teamMembers', () => {
	const active = (agent: string, title: string) =>
		({
			run: { id: title, status: 'running', title },
			current_step: { agent },
		}) as unknown as Schemas.ActiveRunResponse

	it('puts working agents first with what they do and their spend', () => {
		const members = teamMembers(
			[
				teamAgent('a-cap', 'Bernard', { role: 'Capitaine' }),
				teamAgent('a-exe', 'Exécutant'),
				teamAgent('a-off', 'Veilleur', { role: 'Veille', paused: true }),
			],
			[active('Exécutant', 'Corrige le test e2e')],
			[
				{
					agent_id: 'a-exe',
					name: 'Exécutant',
					cost_micros: 8_100_000,
					input_tokens: 0,
					output_tokens: 0,
					runs: 1,
				},
			],
		)
		expect(
			members.map((m) => [m.name, m.state, m.doing, m.costMicros]),
		).toEqual([
			['Exécutant', 'working', 'Corrige le test e2e', 8_100_000],
			['Bernard', 'idle', 'Capitaine · attend une mission', 0],
			['Veilleur', 'paused', 'Veille · en pause', 0],
		])
	})

	it('leaves the cost unknown without spend data', () => {
		const [member] = teamMembers([teamAgent('a', 'A')], [])
		expect(member?.costMicros).toBeUndefined()
	})
})
