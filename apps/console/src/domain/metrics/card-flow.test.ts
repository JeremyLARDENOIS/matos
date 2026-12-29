import type { UseQueryResult } from '@tanstack/react-query'
import { describe, expect, it } from 'vitest'
import type { Schemas } from '#/api/api.client'
import { cardFlowIndicators, formatDelay } from '#/domain/metrics/card-flow'

const result = (
	state: Partial<UseQueryResult<Schemas.CardFlowResponse>>,
): UseQueryResult<Schemas.CardFlowResponse> =>
	state as UseQueryResult<Schemas.CardFlowResponse>

describe('formatDelay', () => {
	it('picks the unit that reads best', () => {
		expect(formatDelay(42)).toBe('42 s')
		expect(formatDelay(23 * 60)).toBe('23 min')
		expect(formatDelay(3600)).toBe('1 h')
		expect(formatDelay(3600 + 5 * 60)).toBe('1 h 05')
		expect(formatDelay(2 * 86400 + 3 * 3600)).toBe('2 j 3 h')
		expect(formatDelay(2 * 86400)).toBe('2 j')
	})
})

describe('cardFlowIndicators', () => {
	it('reads the three figures from the API', () => {
		const items = cardFlowIndicators(
			result({
				data: {
					finished: 38,
					finished_first_time: 31,
					proposed: 52,
					proposed_validated: 44,
					proposed_rejected: 8,
					decision_delay_median_seconds: 1380,
				},
			}),
		)
		expect(items.map((item) => [item.label, item.value, item.sub])).toEqual([
			['Tâches terminées', '38', 'dont 31 validées du premier coup'],
			['Cartes proposées', '52', '44 validées, 8 rejetées'],
			['Délai avant décision', '23 min', 'médiane, proposition → humain'],
		])
	})

	it('shows a dash without a median', () => {
		const items = cardFlowIndicators(
			result({
				data: {
					finished: 0,
					finished_first_time: 0,
					proposed: 0,
					proposed_validated: 0,
					proposed_rejected: 0,
					decision_delay_median_seconds: null,
				},
			}),
		)
		expect(items[2]?.value).toBe('—')
		expect(items[2]?.sub).toBe('Aucune décision sur la période')
	})

	it('says when the figures are loading or unavailable', () => {
		expect(cardFlowIndicators(result({ isError: false }))[0]?.sub).toBe(
			'Chargement…',
		)
		expect(cardFlowIndicators(result({ isError: true }))[1]?.sub).toBe(
			'Indisponible',
		)
	})
})
