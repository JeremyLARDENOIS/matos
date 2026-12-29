import type { Schemas } from '#/api/api.client'
import { dailySeries, dayLabel } from '#/domain/dashboard/chart'
import {
	formatCost,
	formatCount,
	formatTokens,
} from '#/domain/dashboard/format'
import { type Money, USD_MONEY } from '#/lib/format'

export type ActivityMode = 'runs' | 'tokens' | 'cost'

export const ACTIVITY_MODES: ReadonlyArray<{
	id: ActivityMode
	label: string
	chartLabel: string
}> = [
	{
		id: 'runs',
		label: 'Exécutions',
		chartLabel: 'Exécutions par jour sur 14 jours',
	},
	{ id: 'tokens', label: 'Jetons', chartLabel: 'Jetons par jour sur 14 jours' },
	{
		id: 'cost',
		label: 'Coût',
		chartLabel: 'Coût par jour en dollars sur 14 jours',
	},
]

type Row = Schemas.CostRowResponse

const PICK: Readonly<Record<ActivityMode, (row: Row) => number>> = {
	runs: (row) => row.runs,
	tokens: (row) => row.input_tokens + row.output_tokens,
	cost: (row) => row.cost_micros,
}

export function activitySeries(
	rows: ReadonlyArray<Row>,
	days: ReadonlyArray<string>,
	mode: ActivityMode,
): ReadonlyArray<number> {
	return dailySeries(rows, days, PICK[mode])
}

const sum = (values: ReadonlyArray<number>): number =>
	values.reduce((a, b) => a + b, 0)

export function activityCaption(
	rows: ReadonlyArray<Row>,
	days: ReadonlyArray<string>,
	mode: ActivityMode,
	money: Money = USD_MONEY,
): string {
	const series = activitySeries(rows, days, mode)
	const total = sum(series)
	if (mode === 'runs') {
		const peak = Math.max(0, ...series)
		const day = days[series.indexOf(peak)]
		const runs = `${formatCount(total)} ${total > 1 ? 'exécutions' : 'exécution'}`
		return day
			? `${runs}, ${formatCount(peak)} au plus haut le ${dayLabel(day)}`
			: runs
	}
	if (mode === 'tokens') {
		const input = sum(dailySeries(rows, days, (row) => row.input_tokens))
		const share = total > 0 ? Math.round((input / total) * 100) : 0
		return `${formatTokens(total)} jetons, dont ${share}\u00a0% en entrée`
	}
	const average = days.length > 0 ? total / days.length : 0
	return `${formatCost(total, money)}, soit ${formatCost(average, money)} par jour en moyenne`
}
