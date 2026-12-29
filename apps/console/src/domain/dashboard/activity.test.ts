import { describe, expect, it } from 'vitest'
import type { Schemas } from '#/api/api.client'
import { activityCaption, activitySeries } from '#/domain/dashboard/activity'

const DAYS = ['2026-12-17', '2026-12-18', '2026-12-19']

const row = (
	key: string,
	runs: number,
	input_tokens: number,
	output_tokens: number,
	cost_micros: number,
): Schemas.CostRowResponse => ({
	key,
	runs,
	input_tokens,
	output_tokens,
	cost_micros,
})

const ROWS = [
	row('2026-12-17', 4, 600, 400, 1_000_000),
	row('2026-12-18T00:00:00Z', 9, 900, 100, 2_000_000),
]

describe('activitySeries', () => {
	it('picks one value per day for the chosen measure', () => {
		expect(activitySeries(ROWS, DAYS, 'runs')).toEqual([4, 9, 0])
		expect(activitySeries(ROWS, DAYS, 'tokens')).toEqual([1000, 1000, 0])
		expect(activitySeries(ROWS, DAYS, 'cost')).toEqual([
			1_000_000, 2_000_000, 0,
		])
	})
})

describe('activityCaption', () => {
	it('names the total runs and the busiest day', () => {
		expect(activityCaption(ROWS, DAYS, 'runs')).toBe(
			'13 exécutions, 9 au plus haut le 18 déc.',
		)
	})

	it('gives the share of input tokens', () => {
		expect(activityCaption(ROWS, DAYS, 'tokens')).toBe(
			'2 k jetons, dont 75\u00a0% en entrée',
		)
	})

	it('gives the total cost and the daily average', () => {
		const caption = activityCaption(ROWS, DAYS, 'cost')
		expect(caption).toMatch(/^3,00.*, soit 1,00.* par jour en moyenne$/)
	})
})
