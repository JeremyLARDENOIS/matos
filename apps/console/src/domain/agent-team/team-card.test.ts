import { describe, expect, it } from 'vitest'
import {
	accessSummary,
	activityByAgent,
	activityWindow,
	agentState,
	runsLabel,
	tileLayout,
} from '#/domain/agent-team/team-card'
import { teamAgent } from '#/test-utils/team-agents'

const spend = (agent_id: string | null, runs: number, cost_micros: number) => ({
	agent_id,
	name: agent_id ?? 'inconnu',
	runs,
	cost_micros,
	input_tokens: 0,
	output_tokens: 0,
})

describe('team card', () => {
	it('covers the last fourteen days', () => {
		expect(activityWindow(new Date('2026-12-20T12:00:00Z'))).toEqual({
			from: '2026-12-06T12:00:00.000Z',
			to: '2026-12-20T12:00:00.000Z',
		})
	})

	it('sums runs and cost per agent and skips rows without an agent', () => {
		const byAgent = activityByAgent([
			spend('a', 2, 100),
			spend('a', 3, 50),
			spend(null, 9, 900),
		])
		expect(byAgent.get('a')).toEqual({ runs: 5, costMicros: 150 })
		expect(byAgent.size).toBe(1)
	})

	it('derives the state from archive, pause and status', () => {
		expect(agentState(teamAgent('a', 'A', { archived: true }))).toBe('archived')
		expect(agentState(teamAgent('a', 'A', { paused: true }))).toBe('paused')
		expect(agentState(teamAgent('a', 'A', { status: 'running' }))).toBe(
			'working',
		)
		expect(agentState(teamAgent('a', 'A'))).toBe('available')
	})

	it('summarises the grants of an agent', () => {
		expect(accessSummary(teamAgent('a', 'A'))).toBeNull()
		expect(
			accessSummary(
				teamAgent('a', 'A', {
					repository_grants: ['o/a', 'o/b'],
					connector_grants: ['c'],
				}),
			),
		).toBe('2 dépôts · 1 connecteur')
	})

	it('labels the runs and keeps the tile layout stable and bounded', () => {
		expect(runsLabel(1)).toBe('1 exécution · 14 j')
		expect(runsLabel(64)).toBe('64 exécutions · 14 j')
		for (const hue of [0, 109, 286, 359]) {
			const { tilt, rule } = tileLayout(hue)
			expect(tilt).toBeGreaterThanOrEqual(-6)
			expect(tilt).toBeLessThanOrEqual(6)
			expect(rule).toBeGreaterThanOrEqual(24)
			expect(rule).toBeLessThanOrEqual(70)
			expect(tileLayout(hue)).toEqual({ tilt, rule })
		}
	})
})
