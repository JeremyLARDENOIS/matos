import { useState } from 'react'
import {
	type AgentUsage,
	agentUsage,
	taskTimes,
	type UsagePeriod,
	usageWindow,
} from '#/domain/agent-team/agent-usage'
import { useAgentRuns } from '#/domain/agent-team/hooks/use-agent-runs'
import { useDayCosts } from '#/domain/metrics/hooks/use-metrics'

const DEFAULT_PERIOD: UsagePeriod = 30

export interface AgentUsageView {
	period: UsagePeriod
	onPeriodChange: (period: UsagePeriod) => void
	status: 'loading' | 'error' | 'ready'
	costStatus: 'loading' | 'error' | 'ready'
	complete: boolean
	comparable: boolean
	usage: AgentUsage
	previous: AgentUsage['total']
	taskTimes: ReadonlyMap<string, number>
}

const statusOf = (query: { isError: boolean; isPending: boolean }) =>
	query.isError ? 'error' : query.isPending ? 'loading' : 'ready'

export function useAgentUsage(
	agentId: string,
	createdAt: string,
): AgentUsageView {
	const [period, setPeriod] = useState<UsagePeriod>(DEFAULT_PERIOD)
	const now = Date.now()
	const window = usageWindow(new Date(now), period)
	const both = usageWindow(new Date(now), period * 2)
	const before = {
		from: both.from,
		to: window.from,
		days: both.days.slice(0, period),
	}
	const runs = useAgentRuns(agentId, both.from)
	const costs = useDayCosts({
		window: { from: both.from, to: both.to },
		agentId,
		cardId: '',
	})
	const allRuns = runs.data?.runs ?? []
	const rows = costs.data?.rows ?? []
	const complete = runs.data?.complete ?? true
	return {
		period,
		onPeriodChange: setPeriod,
		status: statusOf(runs),
		costStatus: statusOf(costs),
		complete,
		comparable: complete && Date.parse(createdAt) <= Date.parse(before.from),
		usage: agentUsage(allRuns, rows, window, now),
		previous: agentUsage(allRuns, rows, before, now).total,
		taskTimes: taskTimes(allRuns, window, now),
	}
}
