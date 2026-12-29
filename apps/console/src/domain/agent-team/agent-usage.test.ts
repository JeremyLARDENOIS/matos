import { describe, expect, it } from 'vitest'
import type { Schemas } from '#/api/api.client'
import {
	agentUsage,
	axisMax,
	taskTimes,
	usageWindow,
} from '#/domain/agent-team/agent-usage'

const NOW = new Date('2026-12-23T12:00:00Z')
const MINUTE = 60_000

function run(
	id: string,
	change: Partial<Schemas.RunResponse> = {},
): Schemas.RunResponse {
	return {
		id,
		card_id: 'c-1',
		created_at: '2026-12-22T10:00:00Z',
		started_at: '2026-12-22T10:00:00Z',
		finished_at: '2026-12-22T10:10:00Z',
		initiated_by: 'u',
		pipeline: [],
		status: 'succeeded',
		...change,
	}
}

describe('agentUsage', () => {
	const window = usageWindow(NOW, 7)

	it('covers whole UTC days, today included', () => {
		expect(window.from).toBe('2026-12-17T00:00:00.000Z')
		expect(window.days).toHaveLength(7)
		expect(window.days.at(-1)).toBe('2026-12-23')
	})

	it('counts a task once in the total and on each day it was worked on', () => {
		const usage = agentUsage(
			[
				run('r-1'),
				run('r-2'),
				run('r-3', {
					started_at: '2026-12-21T10:00:00Z',
					finished_at: '2026-12-21T10:30:00Z',
				}),
				run('r-4', { card_id: 'c-2' }),
			],
			[{ day: '2026-12-22', cost_micros: 500 }],
			window,
			NOW.getTime(),
		)
		expect(usage.total.tasks).toBe(2)
		expect(usage.total.runs).toBe(4)
		expect(usage.total.timeMs).toBe(60 * MINUTE)
		expect(usage.total.costMicros).toBe(500)
		const day = usage.days.find(({ day }) => day === '2026-12-22')
		expect(day).toMatchObject({ tasks: 2, runs: 3, timeMs: 30 * MINUTE })
		expect(usage.days.find(({ day }) => day === '2026-12-21')?.tasks).toBe(1)
	})

	it('leaves out the runs of another period', () => {
		const usage = agentUsage(
			[
				run('old', {
					created_at: '2026-12-01T10:00:00Z',
					started_at: '2026-12-01T10:00:00Z',
				}),
			],
			[],
			window,
			NOW.getTime(),
		)
		expect(usage.total.runs).toBe(0)
		expect(usage.total.successRate).toBeNull()
		expect(usage.total.medianMs).toBeNull()
	})

	it('rates only the runs that succeeded or failed', () => {
		const usage = agentUsage(
			[
				run('r-1'),
				run('r-2', { finished_at: '2026-12-22T10:20:00Z' }),
				run('r-3', { status: 'failed', finished_at: '2026-12-22T10:02:00Z' }),
				run('r-4', { status: 'cancelled' }),
				run('r-5', {
					status: 'queued',
					started_at: null,
					finished_at: null,
				}),
			],
			[],
			window,
			NOW.getTime(),
		)
		expect(usage.total).toMatchObject({
			succeeded: 2,
			failed: 1,
			other: 2,
			medianMs: 10 * MINUTE,
		})
		expect(usage.total.successRate).toBeCloseTo(2 / 3)
	})

	it('counts a running execution up to now', () => {
		const usage = agentUsage(
			[
				run('r-1', {
					status: 'running',
					started_at: '2026-12-23T11:45:00Z',
					finished_at: null,
				}),
			],
			[],
			window,
			NOW.getTime(),
		)
		expect(usage.total.timeMs).toBe(15 * MINUTE)
	})
})

describe('taskTimes', () => {
	it('adds up the time spent on each task', () => {
		const times = taskTimes(
			[run('r-1'), run('r-2'), run('r-3', { card_id: null })],
			usageWindow(NOW, 7),
			NOW.getTime(),
		)
		expect([...times]).toEqual([['c-1', 20 * MINUTE]])
	})
})

describe('axisMax', () => {
	it('keeps the middle of a count axis whole', () => {
		expect([0, 1, 3, 5, 9, 12].map((v) => axisMax('runs', v))).toEqual([
			2, 2, 4, 6, 10, 20,
		])
	})

	it('rounds time to a readable duration', () => {
		expect(axisMax('time', 80_000)).toBe(2 * MINUTE)
		expect(axisMax('time', 45 * MINUTE)).toBe(60 * MINUTE)
		expect(axisMax('time', 30 * 60 * MINUTE)).toBe(48 * 60 * MINUTE)
	})

	it('never draws a cost axis below two cents', () => {
		expect(axisMax('cost', 300)).toBe(20_000)
		expect(axisMax('cost', 1_200_000)).toBe(2_000_000)
	})
})
