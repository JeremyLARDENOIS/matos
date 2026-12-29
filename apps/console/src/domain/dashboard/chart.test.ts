import { describe, expect, it } from 'vitest'
import {
	axisDates,
	barHeights,
	dailySeries,
	dayLabel,
	dayWindow,
} from '#/domain/dashboard/chart'

describe('barHeights', () => {
	it('scales to the tallest bar and keeps a stub for quiet days', () => {
		expect(barHeights([0, 2, 4])).toEqual([3, 50, 100])
	})

	it('draws nothing when every value is zero', () => {
		expect(barHeights([0, 0])).toEqual([])
		expect(barHeights([])).toEqual([])
	})
})

describe('dayWindow', () => {
	it('lists the last days ending today in UTC', () => {
		const window = dayWindow(new Date('2026-11-18T15:30:00Z'), 3)
		expect(window.days).toEqual(['2026-11-16', '2026-11-17', '2026-11-18'])
		expect(window.from).toBe('2026-11-16T00:00:00.000Z')
		expect(window.to).toBe('2026-11-19T00:00:00.000Z')
	})
})

describe('dailySeries', () => {
	it('fills the missing days with zeros', () => {
		const rows = [{ key: '2026-11-17T00:00:00Z', runs: 4 }]
		const series = dailySeries(
			rows,
			['2026-11-16', '2026-11-17'],
			(row) => row.runs,
		)
		expect(series).toEqual([0, 4])
	})
})

describe('dayLabel', () => {
	it('prints the day and the short month in French', () => {
		expect(dayLabel('2026-12-18')).toBe('18 déc.')
	})
})

describe('axisDates', () => {
	it('labels the first, middle and last day', () => {
		expect(axisDates(['2026-11-04', '2026-11-05', '2026-11-06'])).toHaveLength(
			3,
		)
		expect(axisDates(['2026-11-04'])).toHaveLength(1)
	})
})
