import { Link } from '@tanstack/react-router'
import { Tabs } from 'radix-ui'
import { useState } from 'react'
import { Button } from '#/components/ui/button'
import { Skeleton } from '#/components/ui/skeleton'
import {
	USAGE_PERIODS,
	type UsageMetric,
	type UsageTotal,
} from '#/domain/agent-team/agent-usage'
import type { AgentUsageView } from '#/domain/agent-team/hooks/use-agent-usage'
import { DetailSection } from '#/domain/agent-team/ui/panel'
import { OUTCOMES } from '#/domain/agent-team/ui/run-outcomes'
import { formatMetric, UsageChart } from '#/domain/agent-team/ui/usage-chart'
import { DataTable, Td, Th, Tr } from '#/domain/audit/ui/data-table'
import { deltaPercent } from '#/domain/metrics/charts'
import { formatWeekdayUtc, type Money } from '#/lib/format'
import { cn } from '#/lib/utils'

interface Props {
	agentId: string
	view: AgentUsageView
	money: Money
}

const TILES: ReadonlyArray<{
	metric: UsageMetric
	label: string
	caption: string
	pick: (total: UsageTotal) => number
}> = [
	{
		metric: 'tasks',
		label: 'Tâches',
		caption: 'Tâches différentes sur lesquelles l’agent a travaillé, par jour.',
		pick: (total) => total.tasks,
	},
	{
		metric: 'runs',
		label: 'Exécutions',
		caption: 'Exécutions démarrées, par jour.',
		pick: (total) => total.runs,
	},
	{
		metric: 'time',
		label: 'Temps passé',
		caption: 'Durée des exécutions, pauses et attentes comprises, par jour.',
		pick: (total) => total.timeMs,
	},
	{
		metric: 'cost',
		label: 'Coût',
		caption: 'Coût des modèles utilisés, par jour.',
		pick: (total) => total.costMicros,
	},
]

const isMetric = (value: string): value is UsageMetric =>
	TILES.some((tile) => tile.metric === value)

function trend(current: number, previous: number): string | null {
	const delta = deltaPercent(current, previous)
	if (delta === null) return null
	const rounded = Math.round(delta)
	if (rounded === 0) return 'stable'
	return `${rounded > 0 ? '+' : '−'}${Math.abs(rounded)} %`
}

function PeriodPicker({
	period,
	onPeriodChange,
}: Pick<AgentUsageView, 'period' | 'onPeriodChange'>) {
	return (
		<fieldset
			aria-label="Période"
			className="m-0 flex gap-0.5 rounded-md border-0 bg-secondary p-0.5"
		>
			{USAGE_PERIODS.map((value) => (
				<button
					key={value}
					type="button"
					aria-pressed={period === value}
					onClick={() => onPeriodChange(value)}
					className={cn(
						'min-h-6 cursor-pointer rounded-sm px-2.5 text-[12.5px] focus-visible:outline-2 focus-visible:outline-ring',
						period === value
							? 'bg-card font-medium text-foreground shadow-xs'
							: 'hover:text-foreground',
					)}
				>
					{value} jours
				</button>
			))}
		</fieldset>
	)
}

function UsageTable({ view, money }: Pick<Props, 'view' | 'money'>) {
	const days = [...view.usage.days].reverse()
	return (
		<div className="max-h-[152px] overflow-y-auto">
			<DataTable>
				<thead>
					<tr>
						<Th>Jour</Th>
						{TILES.map(({ metric, label }) => (
							<Th key={metric} className="text-right">
								{label}
							</Th>
						))}
					</tr>
				</thead>
				<tbody>
					{days.map((day) => (
						<Tr key={day.day}>
							<Td>{formatWeekdayUtc(new Date(`${day.day}T00:00:00Z`))}</Td>
							<Td className="figures text-right">
								{formatMetric('tasks', day.tasks, money)}
							</Td>
							<Td className="figures text-right">
								{formatMetric('runs', day.runs, money)}
							</Td>
							<Td className="figures text-right">
								{formatMetric('time', day.timeMs, money)}
							</Td>
							<Td className="figures text-right">
								{view.costStatus === 'ready'
									? formatMetric('cost', day.costMicros, money)
									: '—'}
							</Td>
						</Tr>
					))}
				</tbody>
			</DataTable>
		</div>
	)
}

function EmptyUsage({ agentId, period }: { agentId: string; period: number }) {
	return (
		<div className="flex h-[152px] flex-col items-center justify-center gap-3 text-center">
			<p className="m-0 text-muted-foreground">
				Aucune activité sur les {period} derniers jours.
			</p>
			<Button asChild variant="outline" size="sm">
				<Link to="/tasks/nouvelle" search={{ agent: agentId }}>
					Assigner une tâche
				</Link>
			</Button>
		</div>
	)
}

export function UsageSection({ agentId, view, money }: Props) {
	const [metric, setMetric] = useState<UsageMetric>('tasks')
	const [table, setTable] = useState(false)
	const { usage, previous, period, status, costStatus } = view
	const empty = usage.total.runs === 0 && usage.total.costMicros === 0
	return (
		<Tabs.Root
			value={metric}
			onValueChange={(value) => {
				if (isMetric(value)) setMetric(value)
			}}
		>
			<DetailSection
				title="Activité"
				flush
				actions={
					<PeriodPicker period={period} onPeriodChange={view.onPeriodChange} />
				}
			>
				<Tabs.List
					aria-label="Mesure"
					className="grid grid-cols-2 gap-px border-b bg-border sm:grid-cols-4"
				>
					{TILES.map((tile) => {
						const known =
							status === 'ready' &&
							(tile.metric !== 'cost' || costStatus === 'ready')
						const loading =
							status === 'loading' ||
							(tile.metric === 'cost' && costStatus === 'loading')
						const value = tile.pick(usage.total)
						const change =
							known && view.comparable
								? trend(value, tile.pick(previous))
								: null
						const shown = known ? formatMetric(tile.metric, value, money) : '—'
						const comparison = change && `${change} vs ${period} j avant`
						return (
							<Tabs.Trigger
								key={tile.metric}
								value={tile.metric}
								aria-label={[
									tile.label,
									loading ? 'chargement' : shown,
									comparison,
								]
									.filter(Boolean)
									.join(', ')}
								className="group relative flex cursor-pointer flex-col items-start gap-0.5 bg-card px-4 py-2.5 text-left hover:bg-secondary/60 focus-visible:z-10 focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-ring after:absolute after:inset-x-0 after:bottom-0 after:h-0.5 data-[state=active]:after:bg-primary"
							>
								<span className="text-[12.5px] text-muted-foreground group-data-[state=active]:font-medium group-data-[state=active]:text-foreground">
									{tile.label}
								</span>
								{loading ? (
									<Skeleton className="h-6 w-16" />
								) : (
									<span className="text-[18px] leading-6 font-semibold tracking-[-0.02em] whitespace-nowrap">
										{shown}
									</span>
								)}
								{view.comparable ? (
									<span className="min-h-[18px] text-[12px] text-muted-foreground">
										{comparison}
									</span>
								) : null}
							</Tabs.Trigger>
						)
					})}
				</Tabs.List>
				{TILES.map((tile) => (
					<Tabs.Content
						key={tile.metric}
						value={tile.metric}
						className="px-4 pt-2.5 pb-3 focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-ring"
					>
						{status === 'error' ? (
							<p
								role="alert"
								className="m-0 grid h-[152px] place-items-center text-signal-danger"
							>
								Impossible de charger l'activité.
							</p>
						) : status === 'loading' ? (
							<output className="block">
								<span className="sr-only">Chargement de l'activité…</span>
								<Skeleton className="h-[152px] w-full" />
							</output>
						) : empty ? (
							<EmptyUsage agentId={agentId} period={period} />
						) : (
							<>
								<div className="mb-3 flex flex-wrap items-center gap-x-4 gap-y-1 text-[12px] text-muted-foreground">
									<p className="m-0">{tile.caption}</p>
									{tile.metric === 'runs' && !table ? (
										<ul className="m-0 flex list-none flex-wrap gap-x-3 p-0">
											{OUTCOMES.map((outcome) => (
												<li
													key={outcome.key}
													className="flex items-center gap-1.5"
												>
													<span
														aria-hidden="true"
														className={cn('size-2 rounded-[2px]', outcome.tone)}
													/>
													{outcome.label}
												</li>
											))}
										</ul>
									) : null}
									<button
										type="button"
										aria-pressed={table}
										onClick={() => setTable((value) => !value)}
										className="ml-auto cursor-pointer rounded-sm text-link hover:underline focus-visible:outline-2 focus-visible:outline-ring"
									>
										{table ? 'Voir le graphique' : 'Voir le tableau'}
									</button>
								</div>
								{table ? (
									<UsageTable view={view} money={money} />
								) : tile.metric === 'cost' && costStatus === 'error' ? (
									<p
										role="alert"
										className="m-0 grid h-[128px] place-items-center text-signal-danger"
									>
										Impossible de charger le coût.
									</p>
								) : (
									<UsageChart
										key={period}
										days={usage.days}
										metric={tile.metric}
										money={money}
										costKnown={costStatus === 'ready'}
									/>
								)}
								{view.complete ? null : (
									<p className="m-0 mt-3 text-[12px] text-muted-foreground">
										Seules les exécutions les plus récentes sont comptées.
									</p>
								)}
							</>
						)}
					</Tabs.Content>
				))}
			</DetailSection>
		</Tabs.Root>
	)
}
