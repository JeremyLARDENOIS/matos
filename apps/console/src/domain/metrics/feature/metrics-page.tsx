import type { UseQueryResult } from '@tanstack/react-query'
import { useNavigate, useSearch } from '@tanstack/react-router'
import { type ReactNode, useMemo, useRef } from 'react'
import type { Schemas } from '#/api/api.client'
import { Page } from '#/components/layout/page'
import { PageHeader } from '#/components/layout/page-header'
import { SectionTitle } from '#/components/layout/section-title'
import { TabNav } from '#/components/layout/tab-nav'
import { hueOf } from '#/domain/agent-team/agent-identity'
import { useTeamAgents } from '#/domain/agent-team/hooks/use-team-agents'
import { formatCost, formatTokens } from '#/domain/dashboard/format'
import { toDay } from '#/domain/metrics/calendar'
import { cardFlowIndicators } from '#/domain/metrics/card-flow'
import {
	assignSlots,
	deltaPercent,
	fillDays,
	previousWindow,
	topSlices,
} from '#/domain/metrics/charts'
import {
	type MetricsQuery,
	useAgentCostReport,
	useCardFlow,
	useDayCosts,
	useModelCosts,
	useProjectCosts,
	useTaskCosts,
	useUserCosts,
} from '#/domain/metrics/hooks/use-metrics'
import { type CustomRange, PERIODS, periodWindow } from '#/domain/metrics/model'
import {
	agentRows,
	type CostRow,
	type Figures,
	modelRows,
	projectRows,
	totalRuns,
	userRows,
} from '#/domain/metrics/rows'
import {
	DEFAULT_PERIOD,
	type MetricsSearch,
	parseMetricsSearch,
} from '#/domain/metrics/search'
import {
	METRICS_TABS,
	type MetricsTab,
	tabSubject,
} from '#/domain/metrics/tabs'
import { CostBar } from '#/domain/metrics/ui/cost-bar'
import {
	type CostColumn,
	CostTable,
	type RowKind,
} from '#/domain/metrics/ui/cost-table'
import { DailyChart } from '#/domain/metrics/ui/daily-chart'
import { type Indicator, Indicators } from '#/domain/metrics/ui/indicators'
import { MetricsFilters } from '#/domain/metrics/ui/metrics-filters'
import { RangePicker } from '#/domain/metrics/ui/range-picker'
import { useMoney } from '#/domain/organization/hooks/use-money'
import { useCards } from '#/domain/tasks/hooks/use-tasks'
import type { Money } from '#/lib/format'

interface Props {
	tab: MetricsTab
}

interface Report {
	total: Figures
	rows: ReadonlyArray<unknown>
}

function failureMessage(error: unknown): string {
	const status = (error as { status?: number } | null)?.status
	if (status === 403)
		return "Tu n'as pas accès aux métriques de l'organisation."
	if (status === 404) return "L'agent ou la tâche choisi n'existe plus."
	return 'Impossible de charger les métriques.'
}

function ReportView<T extends Report>({
	tab,
	query,
	toRows,
	kind,
	columns,
	slots,
}: {
	tab: MetricsTab
	query: UseQueryResult<T>
	toRows: (rows: T['rows']) => CostRow[]
	kind: RowKind
	columns: ReadonlyArray<CostColumn>
	slots: Map<string, number>
}) {
	const subject = tabSubject(tab)
	const title = `Coût par ${subject.toLowerCase()}`
	if (query.isPending)
		return (
			<section aria-busy="true" className="mt-7">
				<SectionTitle
					title={title}
					description={<output>Chargement…</output>}
				/>
			</section>
		)
	if (query.isError)
		return (
			<section role="alert" className="mt-7">
				<SectionTitle title={title} description={failureMessage(query.error)} />
			</section>
		)
	const { total } = query.data
	const rows = toRows(query.data.rows)
	if (rows.length === 0)
		return (
			<section className="mt-7">
				<SectionTitle
					title="Aucune dépense sur cette période"
					description="Change la période ou retire un filtre."
				/>
			</section>
		)
	const slices = topSlices(
		rows.map((row) => ({
			key: row.key,
			label: row.label,
			value: row.figures.cost_micros,
		})),
	)
	assignSlots(
		slots,
		slices.filter((slice) => !slice.other).map((slice) => slice.key),
	)
	const runs = totalRuns(rows)
	return (
		<>
			<CostBar
				subject={subject.toLowerCase()}
				slices={slices}
				total={total}
				runs={runs}
				slotOf={(key) => slots.get(key) ?? 0}
			/>
			<CostTable
				subject={subject}
				kind={kind}
				columns={columns}
				rows={rows}
				total={total}
				runs={runs}
			/>
		</>
	)
}

interface TabProps {
	query: MetricsQuery
	slots: Map<string, number>
	agents: ReadonlyArray<Schemas.TeamAgentResponse>
}

function ProjectsTab({ query, slots }: TabProps) {
	return (
		<ReportView
			tab="projets"
			query={useProjectCosts(query)}
			toRows={projectRows}
			kind="project"
			columns={['runs', 'tokens', 'cost']}
			slots={slots}
		/>
	)
}

function AgentsTab({ query, slots, agents }: TabProps) {
	const toRows = (rows: ReadonlyArray<Schemas.AgentSpendResponse>) =>
		agentRows(rows).map((row) => {
			const agent = agents.find((item) => item.id === row.key)
			return {
				...row,
				hue: agent?.hue ?? hueOf(row.label),
				sub: row.sub ?? agent?.model,
			}
		})
	return (
		<ReportView
			tab="agents"
			query={useAgentCostReport(query)}
			toRows={toRows}
			kind="agent"
			columns={['runs', 'tokens', 'cost']}
			slots={slots}
		/>
	)
}

function ModelsTab({ query, slots }: TabProps) {
	return (
		<ReportView
			tab="modeles"
			query={useModelCosts(query)}
			toRows={modelRows}
			kind="model"
			columns={['input', 'output', 'cost']}
			slots={slots}
		/>
	)
}

function UsersTab({ query, slots }: TabProps) {
	return (
		<ReportView
			tab="utilisateurs"
			query={useUserCosts(query)}
			toRows={userRows}
			kind="person"
			columns={['tokens', 'cost']}
			slots={slots}
		/>
	)
}

const TAB_VIEWS: Record<MetricsTab, (props: TabProps) => ReactNode> = {
	projets: ProjectsTab,
	agents: AgentsTab,
	modeles: ModelsTab,
	utilisateurs: UsersTab,
}

const capitalize = (text: string) =>
	text.charAt(0).toUpperCase() + text.slice(1)

function costIndicator(
	days: UseQueryResult<Schemas.DayCostsResponse>,
	previousCost: number | undefined,
	periodLabel: string,
	money: Money,
): Indicator {
	if (!days.data)
		return {
			label: 'Coût',
			value: '—',
			sub: days.isError ? 'Indisponible' : 'Chargement…',
		}
	const change =
		previousCost === undefined
			? null
			: deltaPercent(days.data.total.cost_micros, previousCost)
	return {
		label: 'Coût',
		value: formatCost(days.data.total.cost_micros, money),
		sub:
			change === null ? (
				capitalize(periodLabel)
			) : (
				<>
					<span aria-hidden="true">{change >= 0 ? '▲' : '▼'} </span>
					{change >= 0 ? '+' : ''}
					{Math.round(change)} % vs période précédente
				</>
			),
	}
}

function tokensIndicator(
	days: UseQueryResult<Schemas.DayCostsResponse>,
): Indicator {
	if (!days.data)
		return {
			label: 'Jetons',
			value: '—',
			sub: days.isError ? 'Indisponible' : 'Chargement…',
		}
	const { input_tokens, output_tokens } = days.data.total
	return {
		label: 'Jetons',
		value: formatTokens(input_tokens + output_tokens),
		sub: `${formatTokens(input_tokens)} en entrée · ${formatTokens(output_tokens)} en sortie`,
	}
}

function perTaskIndicator(
	tasks: UseQueryResult<Schemas.TaskCostsResponse>,
	money: Money,
): Indicator {
	const label = 'Coût par tâche'
	if (!tasks.data)
		return {
			label,
			value: '—',
			sub: tasks.isError ? 'Indisponible' : 'Chargement…',
		}
	const count = tasks.data.rows.length
	if (count === 0)
		return { label, value: '—', sub: 'Aucune tâche facturée sur la période' }
	const spent = tasks.data.rows.reduce((sum, row) => sum + row.cost_micros, 0)
	return {
		label,
		value: formatCost(spent / count, money),
		sub: `${formatCost(spent, money)} pour ${count} ${count > 1 ? 'tâches' : 'tâche'}`,
	}
}

function MetricsBody({
	tab,
	query,
	periodLabel,
	agents,
}: {
	tab: MetricsTab
	query: MetricsQuery
	periodLabel: string
	agents: ReadonlyArray<Schemas.TeamAgentResponse>
}) {
	const money = useMoney()
	const days = useDayCosts(query)
	const tasks = useTaskCosts(query)
	const flow = useCardFlow(query.window)
	const beforeWindow = useMemo(
		() => previousWindow(query.window),
		[query.window],
	)
	const beforeDays = useDayCosts({ ...query, window: beforeWindow })
	const slots = useRef(new Map<string, number>())
	const points = useMemo(
		() => (days.data ? fillDays(days.data.rows, query.window) : undefined),
		[days.data, query.window],
	)
	const before = useMemo(
		() =>
			beforeDays.data
				? fillDays(beforeDays.data.rows, beforeWindow)
				: undefined,
		[beforeDays.data, beforeWindow],
	)
	const TabView = TAB_VIEWS[tab]
	return (
		<>
			<Indicators
				items={[
					costIndicator(
						days,
						beforeDays.data?.total.cost_micros,
						periodLabel,
						money,
					),
					tokensIndicator(days),
					perTaskIndicator(tasks, money),
					...cardFlowIndicators(flow),
				]}
			/>
			<TabView query={query} slots={slots.current} agents={agents} />
			{points ? (
				<section aria-labelledby="metrics-evolution" className="mt-9">
					<SectionTitle
						id="metrics-evolution"
						title="Évolution"
						description="Coût par jour sur la période."
					/>
					<DailyChart points={points} previous={before} />
				</section>
			) : null}
		</>
	)
}

export function MetricsPage({ tab }: Props) {
	const navigate = useNavigate()
	const search = parseMetricsSearch(useSearch({ strict: false }))
	const period = search.periode ?? DEFAULT_PERIOD
	const range = useMemo<CustomRange>(
		() => ({ from: search.du ?? '', to: search.au ?? '' }),
		[search.du, search.au],
	)
	const agentId = search.agent ?? ''
	const cardId = search.tache ?? ''
	const update = (patch: MetricsSearch) =>
		void navigate({
			to: '/metrics/{-$tab}',
			params: { tab },
			search: parseMetricsSearch({ ...search, ...patch }),
			replace: true,
		})
	const agents = useTeamAgents().data?.items ?? []
	const cards = useCards().data?.items ?? []
	const window = useMemo(
		() => periodWindow(period, new Date(), range),
		[period, range],
	)
	const today = toDay(new Date())
	const periodLabel =
		PERIODS.find((item) => item.value === period)?.label.toLowerCase() ?? ''
	return (
		<Page>
			<PageHeader
				title="Métriques"
				description="Ce que ton équipe produit, à quel rythme, et pour combien."
				actions={
					<RangePicker
						period={period}
						range={range}
						today={today}
						onChange={(next, picked) =>
							update({ periode: next, du: picked.from, au: picked.to })
						}
					/>
				}
			/>
			<div className="flex flex-wrap items-center justify-between gap-3">
				<TabNav
					variant="segmented"
					className="mb-0"
					label="Vues des métriques"
					tabs={METRICS_TABS.map((item) => ({
						label: item.label,
						link: {
							to: '/metrics/{-$tab}',
							params: { tab: item.slug },
							search: (previous: Record<string, unknown>) => previous,
						},
					}))}
				/>
				<div className="flex flex-wrap gap-2">
					<MetricsFilters
						agents={agents.map((agent) => ({ id: agent.id, name: agent.name }))}
						tasks={cards.map((card) => ({ id: card.id, name: card.title }))}
						agentId={agentId}
						cardId={cardId}
						onAgent={(id) => update({ agent: id })}
						onCard={(id) => update({ tache: id })}
					/>
				</div>
			</div>
			<MetricsBody
				tab={tab}
				query={{ window, agentId, cardId }}
				periodLabel={periodLabel}
				agents={agents}
			/>
		</Page>
	)
}
