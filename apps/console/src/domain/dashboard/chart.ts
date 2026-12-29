import { formatDayUtc } from '#/lib/format'
export const CHART_DAYS = 14
const DAY_MS = 86_400_000
const MIN_BAR_PERCENT = 3

export function barHeights(
	values: ReadonlyArray<number>,
): ReadonlyArray<number> {
	const max = Math.max(0, ...values)
	if (max <= 0) return []
	return values.map((value) =>
		Math.max(MIN_BAR_PERCENT, Math.round((value / max) * 100)),
	)
}

export interface DayWindow {
	from: string
	to: string
	days: ReadonlyArray<string>
}

export function dayWindow(now: Date, count = CHART_DAYS): DayWindow {
	const end = Date.UTC(
		now.getUTCFullYear(),
		now.getUTCMonth(),
		now.getUTCDate() + 1,
	)
	const days = Array.from({ length: count }, (_, index) =>
		new Date(end - (count - index) * DAY_MS).toISOString().slice(0, 10),
	)
	return {
		from: new Date(end - count * DAY_MS).toISOString(),
		to: new Date(end).toISOString(),
		days,
	}
}

export function dailySeries<Row extends { key: string }>(
	rows: ReadonlyArray<Row>,
	days: ReadonlyArray<string>,
	pick: (row: Row) => number,
): ReadonlyArray<number> {
	const byDay = new Map(rows.map((row) => [row.key.slice(0, 10), row]))
	return days.map((day) => {
		const row = byDay.get(day)
		return row ? pick(row) : 0
	})
}

export const dayLabel = (day: string): string =>
	formatDayUtc(new Date(`${day}T00:00:00Z`))

export function axisDates(days: ReadonlyArray<string>): ReadonlyArray<string> {
	const picks = [0, Math.floor((days.length - 1) / 2), days.length - 1]
	return [...new Set(picks)].flatMap((index) => {
		const day = days[index]
		return day ? [dayLabel(day)] : []
	})
}
