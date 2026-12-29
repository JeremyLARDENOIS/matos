import type { Schemas } from '#/api/api.client'
import { type DayWindow, dayWindow } from '#/domain/dashboard/chart'
import { niceMax } from '#/domain/metrics/charts'

export type UsageMetric = 'tasks' | 'runs' | 'time' | 'cost'

export const USAGE_PERIODS = [7, 30, 90] as const
export type UsagePeriod = (typeof USAGE_PERIODS)[number]

type Run = Schemas.RunResponse

interface Outcomes {
	succeeded: number
	failed: number
	other: number
}

export interface UsageDay extends Outcomes {
	day: string
	tasks: number
	runs: number
	timeMs: number
	costMicros: number
}

export interface UsageTotal extends Outcomes {
	tasks: number
	runs: number
	timeMs: number
	costMicros: number
	successRate: number | null
	medianMs: number | null
}

export interface AgentUsage {
	days: ReadonlyArray<UsageDay>
	total: UsageTotal
}

interface DayCost {
	day: string
	cost_micros: number
}

const MICROS = 1_000_000
const MINUTE = 60_000
const HOUR = 60 * MINUTE
const COUNT_STEPS = [2, 4, 6, 10]
const TIME_STEPS = [
	MINUTE,
	2 * MINUTE,
	4 * MINUTE,
	10 * MINUTE,
	20 * MINUTE,
	30 * MINUTE,
	HOUR,
	2 * HOUR,
	4 * HOUR,
	8 * HOUR,
	12 * HOUR,
	24 * HOUR,
	48 * HOUR,
]
const MIN_COST = 0.02

export const usageWindow = (now: Date, period: number): DayWindow =>
	dayWindow(now, period)

const startOf = (run: Run) => run.started_at ?? run.created_at

const dayOf = (run: Run) => new Date(startOf(run)).toISOString().slice(0, 10)

export function runTime(run: Run, now: number): number {
	if (!run.started_at) return 0
	const end = run.finished_at ? Date.parse(run.finished_at) : now
	return Math.max(0, end - Date.parse(run.started_at))
}

function within(
	runs: ReadonlyArray<Run>,
	window: { from: string; to: string },
) {
	const from = Date.parse(window.from)
	const to = Date.parse(window.to)
	return runs.filter((run) => {
		const start = Date.parse(startOf(run))
		return start >= from && start < to
	})
}

function median(values: ReadonlyArray<number>): number | null {
	const sorted = [...values].sort((a, b) => a - b)
	const middle = Math.floor(sorted.length / 2)
	const upper = sorted[middle]
	if (upper === undefined) return null
	if (sorted.length % 2 === 1) return upper
	return ((sorted[middle - 1] ?? upper) + upper) / 2
}

const sum = (values: ReadonlyArray<number>) =>
	values.reduce((total, value) => total + value, 0)

function summarize(
	runs: ReadonlyArray<Run>,
	costMicros: number,
	now: number,
): Omit<UsageDay, 'day'> {
	const succeeded = runs.filter((run) => run.status === 'succeeded').length
	const failed = runs.filter((run) => run.status === 'failed').length
	return {
		tasks: new Set(runs.flatMap((run) => run.card_id ?? [])).size,
		runs: runs.length,
		succeeded,
		failed,
		other: runs.length - succeeded - failed,
		timeMs: sum(runs.map((run) => runTime(run, now))),
		costMicros,
	}
}

export function agentUsage(
	allRuns: ReadonlyArray<Run>,
	costs: ReadonlyArray<DayCost>,
	window: DayWindow,
	now: number,
): AgentUsage {
	const runs = within(allRuns, window)
	const byDay = new Map<string, Run[]>()
	for (const run of runs) {
		const day = dayOf(run)
		byDay.set(day, [...(byDay.get(day) ?? []), run])
	}
	const costByDay = new Map(costs.map((row) => [row.day, row.cost_micros]))
	const days = window.days.map((day) => ({
		day,
		...summarize(byDay.get(day) ?? [], costByDay.get(day) ?? 0, now),
	}))
	const total = summarize(runs, sum(days.map((day) => day.costMicros)), now)
	const ended = total.succeeded + total.failed
	return {
		days,
		total: {
			...total,
			successRate: ended > 0 ? total.succeeded / ended : null,
			medianMs: median(
				runs
					.filter(
						(run) => run.status === 'succeeded' || run.status === 'failed',
					)
					.map((run) => runTime(run, now)),
			),
		},
	}
}

export function taskTimes(
	runs: ReadonlyArray<Run>,
	window: DayWindow,
	now: number,
): ReadonlyMap<string, number> {
	const times = new Map<string, number>()
	for (const run of within(runs, window)) {
		if (!run.card_id) continue
		times.set(run.card_id, (times.get(run.card_id) ?? 0) + runTime(run, now))
	}
	return times
}

export function metricValue(day: UsageDay, metric: UsageMetric): number {
	switch (metric) {
		case 'tasks':
			return day.tasks
		case 'runs':
			return day.runs
		case 'time':
			return day.timeMs
		case 'cost':
			return day.costMicros
	}
}

export function axisMax(metric: UsageMetric, highest: number): number {
	switch (metric) {
		case 'tasks':
		case 'runs':
			return COUNT_STEPS.find((step) => highest <= step) ?? niceMax(highest)
		case 'time':
			return (
				TIME_STEPS.find((step) => highest <= step) ??
				niceMax(highest / HOUR) * HOUR
			)
		case 'cost':
			return Math.round(niceMax(Math.max(MIN_COST, highest / MICROS)) * MICROS)
	}
}
