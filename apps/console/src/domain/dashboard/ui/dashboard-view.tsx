import type { UseQueryResult } from '@tanstack/react-query'
import type { ReactNode } from 'react'
import type { Schemas } from '#/api/api.client'
import { Page } from '#/components/layout/page'
import {
	type ActivityMode,
	activityCaption,
	activitySeries,
} from '#/domain/dashboard/activity'
import { axisDates, barHeights } from '#/domain/dashboard/chart'
import {
	formatCost,
	formatCount,
	formatTokens,
} from '#/domain/dashboard/format'
import { guardrailFigures } from '#/domain/dashboard/guardrails'
import {
	activeAgentCount,
	attentionItems,
	cardStats,
	teamMembers,
} from '#/domain/dashboard/stats'
import { ActivitySection } from '#/domain/dashboard/ui/activity-section'
import { AttentionList } from '#/domain/dashboard/ui/attention-list'
import { GuardrailsFooter } from '#/domain/dashboard/ui/guardrails-footer'
import { statusOf } from '#/domain/dashboard/ui/section-state'
import { StartTiles } from '#/domain/dashboard/ui/start-tiles'
import { TeamGrid } from '#/domain/dashboard/ui/team-grid'
import { useMoney } from '#/domain/organization/hooks/use-money'
import { cn } from '#/lib/utils'

interface Props {
	active: UseQueryResult<Schemas.ActiveRunListResponse>
	runs: UseQueryResult<Schemas.RunListResponse>
	costs: UseQueryResult<Schemas.CostsResponse>
	days: ReadonlyArray<string>
	cards: UseQueryResult<Schemas.CardListResponse>
	agents: UseQueryResult<Schemas.TeamAgentResponse[]>
	approvals: UseQueryResult<Schemas.ApprovalListResponse>
	audit: UseQueryResult<Schemas.AuditSummaryResponse>
	auditDays: number
	spend: UseQueryResult<Schemas.AgentSpendResponse[]>
	composer: ReactNode
	mode: ActivityMode
	onModeChange: (mode: ActivityMode) => void
}

const TEAM_LIMIT = 4
const LOADING = '…'
const UNAVAILABLE = '–'

function figure<T>(
	query: UseQueryResult<T>,
	read: (data: T) => ReactNode,
): ReactNode {
	if (query.isError) return UNAVAILABLE
	return query.data === undefined ? LOADING : read(query.data)
}

function workingLine(count: number): string {
	if (count === 0) return 'Aucun agent au travail'
	return `${formatCount(count)} ${count > 1 ? 'agents au travail' : 'agent au travail'}`
}

function proposedLine(count: number): string {
	if (count === 0) return "aucune tâche n'attend ta validation"
	return `${formatCount(count)} ${count > 1 ? 'tâches attendent ta validation' : 'tâche attend ta validation'}`
}

function LiveStatus({ broken }: { broken: boolean }) {
	return (
		<span className="inline-flex min-h-9 items-center gap-2 rounded-md bg-secondary px-3.5 text-[13px] text-foreground squircle">
			<span
				aria-hidden="true"
				className={cn(
					'size-1.5 rounded-full',
					broken ? 'bg-signal-attention' : 'bg-signal-success',
				)}
			/>
			{broken ? 'Temps réel interrompu' : 'Temps réel'}
		</span>
	)
}

export function DashboardView({
	active,
	runs,
	costs,
	days,
	cards,
	agents,
	approvals,
	audit,
	auditDays,
	spend,
	composer,
	mode,
	onModeChange,
}: Props) {
	const money = useMoney()
	const activeItems = active.data?.items ?? []
	const cardItems = cards.data?.items ?? []
	const costRows = costs.data?.rows ?? []
	const stats = cardStats(cardItems)
	const members = teamMembers(agents.data ?? [], activeItems, spend.data)
	const working = agents.data
		? members.filter((m) => m.state === 'working').length
		: activeAgentCount(activeItems)
	const totalRuns = costRows.reduce((total, row) => total + row.runs, 0)
	const heights = barHeights(activitySeries(costRows, days, mode))

	const attentionStatus =
		cards.isError || runs.isError
			? 'error'
			: cards.isPending || runs.isPending || approvals.isPending
				? 'loading'
				: 'ready'

	return (
		<Page className="gap-12 pt-8 pb-12 md:pt-12">
			<header className="flex flex-wrap items-start justify-between gap-5">
				<div className="min-w-0">
					<h1 className="m-0 text-[34px] leading-[1.05] font-semibold tracking-[-0.045em] md:text-[46px]">
						Proposer. Valider. Tracer.
					</h1>
					<p className="m-0 mt-4 text-base text-muted-foreground">
						Tes agents proposent le travail, tu décides, tout est audité.
						{cards.data && (agents.data || active.data) ? (
							<>
								{' '}
								<span className="text-foreground">
									{`${workingLine(working)} · ${proposedLine(stats.proposed)}.`}
								</span>
							</>
						) : null}
					</p>
				</div>
				<LiveStatus broken={active.isError} />
			</header>
			<section aria-label="Nouvelle tâche" className="-mt-5">
				{composer}
			</section>
			<StartTiles />
			<AttentionList
				status={attentionStatus}
				items={attentionItems(
					cardItems,
					runs.data?.items ?? [],
					approvals.data,
				)}
			/>
			<ActivitySection
				mode={mode}
				onModeChange={onModeChange}
				kpis={[
					{
						label: 'Exécutions',
						value: figure(costs, () => formatCount(totalRuns)),
						sub: active.data
							? `${formatCount(activeItems.length)} en cours`
							: undefined,
					},
					{
						label: 'Tâches ouvertes',
						value: figure(cards, () => formatCount(stats.open)),
						sub: cards.data
							? `${formatCount(stats.inProgress)} en cours, ${formatCount(stats.todo)} à faire`
							: undefined,
					},
					{
						label: 'Proposées',
						value: figure(cards, () => formatCount(stats.proposed)),
						sub: 'attendent un humain',
						attention: stats.proposed > 0,
					},
					{
						label: 'Dépense',
						value: figure(costs, (data) =>
							formatCost(data.total.cost_micros, money),
						),
						sub: costs.data
							? `${formatTokens(costs.data.total.input_tokens + costs.data.total.output_tokens)} jetons`
							: undefined,
					},
				]}
				status={statusOf(costs)}
				caption={activityCaption(costRows, days, mode, money)}
				bars={heights.map((height, index) => ({
					day: days[index] ?? String(index),
					height,
				}))}
				axis={axisDates(days)}
			/>
			<TeamGrid
				status={statusOf(agents)}
				members={members.slice(0, TEAM_LIMIT)}
				hidden={Math.max(0, members.length - TEAM_LIMIT)}
			/>
			<GuardrailsFooter figures={guardrailFigures(audit)} days={auditDays} />
		</Page>
	)
}
