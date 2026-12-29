import { type KeyboardEvent, useRef, useState } from 'react'
import {
	axisMax,
	metricValue,
	type UsageDay,
	type UsageMetric,
} from '#/domain/agent-team/agent-usage'
import { axisDates } from '#/domain/dashboard/chart'
import {
	formatCost,
	formatCount,
	formatDurationTrimmed,
	formatWeekdayUtc,
	type Money,
} from '#/lib/format'
import { cn } from '#/lib/utils'

interface Props {
	days: ReadonlyArray<UsageDay>
	metric: UsageMetric
	money: Money
	costKnown: boolean
}

const GRID = [1, 0.5, 0]

const NAMES: Record<UsageMetric, string> = {
	tasks: 'Tâches',
	runs: 'Exécutions',
	time: 'Temps passé',
	cost: 'Coût',
}

const METRICS: ReadonlyArray<UsageMetric> = ['tasks', 'runs', 'time', 'cost']

export function formatMetric(
	metric: UsageMetric,
	value: number,
	money: Money,
): string {
	switch (metric) {
		case 'tasks':
		case 'runs':
			return formatCount(value)
		case 'time':
			return formatDurationTrimmed(value)
		case 'cost':
			return formatCost(value, money)
	}
}

const dayName = (day: string) => formatWeekdayUtc(new Date(`${day}T00:00:00Z`))

function segmentsOf(day: UsageDay, metric: UsageMetric) {
	if (metric !== 'runs')
		return [
			{ key: metric, value: metricValue(day, metric), tone: 'bg-primary' },
		]
	return [
		{ key: 'other', value: day.other, tone: 'bg-chart-other' },
		{ key: 'failed', value: day.failed, tone: 'bg-signal-danger' },
		{ key: 'succeeded', value: day.succeeded, tone: 'bg-primary' },
	].filter((segment) => segment.value > 0)
}

function DayTooltip({
	day,
	index,
	count,
	money,
	costKnown,
}: {
	day: UsageDay
	index: number
	count: number
	money: Money
	costKnown: boolean
}) {
	const right = index >= count / 2
	return (
		<div
			role="tooltip"
			className="pointer-events-none absolute top-0 z-10 w-max min-w-[168px] rounded-md border bg-popover px-3 py-2 text-[12px] text-popover-foreground shadow-float"
			style={
				right
					? { right: `calc(${((count - index) / count) * 100}% + 6px)` }
					: { left: `calc(${((index + 1) / count) * 100}% + 6px)` }
			}
		>
			<b className="mb-1 block font-semibold">{dayName(day.day)}</b>
			<dl className="m-0 flex flex-col ">
				{METRICS.map((metric) => (
					<div key={metric} className="flex justify-between gap-5">
						<dt className="text-muted-foreground">{NAMES[metric]}</dt>
						<dd className="figures m-0 font-medium">
							{metric === 'cost' && !costKnown
								? '—'
								: formatMetric(metric, metricValue(day, metric), money)}
						</dd>
					</div>
				))}
				{day.failed > 0 ? (
					<div className="flex justify-between gap-5">
						<dt className="text-muted-foreground">Dont échouées</dt>
						<dd className="figures m-0 font-medium">
							{formatCount(day.failed)}
						</dd>
					</div>
				) : null}
			</dl>
		</div>
	)
}

export function UsageChart({ days, metric, money, costKnown }: Props) {
	const [active, setActive] = useState<number | null>(null)
	const [stop, setStop] = useState(days.length - 1)
	const plot = useRef<HTMLFieldSetElement>(null)
	const reachable = Math.min(stop, days.length - 1)
	const max = axisMax(
		metric,
		Math.max(0, ...days.map((day) => metricValue(day, metric))),
	)
	const current = active === null ? undefined : days[active]
	const axis = axisDates(days.map((day) => day.day))

	const move = (event: KeyboardEvent<HTMLButtonElement>, index: number) => {
		const target = {
			ArrowLeft: index - 1,
			ArrowRight: index + 1,
			Home: 0,
			End: days.length - 1,
		}[event.key]
		if (target === undefined) return
		event.preventDefault()
		const next = Math.min(days.length - 1, Math.max(0, target))
		plot.current?.querySelectorAll('button').item(next)?.focus()
	}

	return (
		<div className="flex gap-3">
			<div
				aria-hidden="true"
				className="figures flex h-[128px] w-14 shrink-0 flex-col justify-between text-right text-[11.5px] text-muted-foreground"
			>
				{GRID.map((part) => (
					<span
						key={part}
						className="h-0 whitespace-nowrap leading-none [&>span]:relative [&>span]:-top-[0.5em]"
					>
						<span>{formatMetric(metric, part * max, money)}</span>
					</span>
				))}
			</div>
			<div className="min-w-0 flex-1">
				<fieldset
					ref={plot}
					aria-label={`${NAMES[metric]} par jour, ${days.length} jours`}
					onMouseLeave={() => setActive(null)}
					className="relative m-0 h-[128px] min-w-0 border-0 p-0"
				>
					<div
						aria-hidden="true"
						className="pointer-events-none absolute inset-0 flex flex-col justify-between"
					>
						{GRID.map((part) => (
							<div
								key={part}
								className={cn(
									'h-0 border-t',
									part === 0 ? 'border-foreground/25' : 'border-border',
								)}
							/>
						))}
					</div>
					<div className="relative flex h-full items-stretch">
						{days.map((day, index) => (
							<button
								key={day.day}
								type="button"
								tabIndex={index === reachable ? 0 : -1}
								aria-label={`${dayName(day.day)} : ${formatMetric(metric, metricValue(day, metric), money)}`}
								onMouseEnter={() => setActive(index)}
								onFocus={() => {
									setActive(index)
									setStop(index)
								}}
								onBlur={() => setActive(null)}
								onKeyDown={(event) => move(event, index)}
								className={cn(
									'flex min-w-0 flex-1 cursor-default items-end justify-center rounded-sm px-px focus-visible:outline-2 focus-visible:outline-ring',
									active === index && 'bg-foreground/5',
								)}
							>
								<span className="flex h-full w-full max-w-6 flex-col justify-end gap-0.5 overflow-hidden">
									{segmentsOf(day, metric).map((segment) => (
										<span
											key={segment.key}
											data-segment={segment.key}
											className={cn(
												'block w-full first:rounded-t-[4px]',
												segment.tone,
											)}
											style={{
												height: `${(segment.value / max) * 100}%`,
												minHeight: segment.value > 0 ? 3 : 0,
											}}
										/>
									))}
								</span>
							</button>
						))}
					</div>
					{current && active !== null ? (
						<DayTooltip
							day={current}
							index={active}
							count={days.length}
							money={money}
							costKnown={costKnown}
						/>
					) : null}
				</fieldset>
				<div className="mt-1.5 flex justify-between text-[11.5px] text-muted-foreground">
					{axis.map((label, index) => (
						<span key={label}>
							{index === axis.length - 1 ? "Aujourd'hui" : label}
						</span>
					))}
				</div>
			</div>
		</div>
	)
}
