import type { UseQueryResult } from '@tanstack/react-query'
import { describe, expect, it } from 'vitest'
import type { Schemas } from '#/api/api.client'
import { guardrailFigures } from '#/domain/dashboard/guardrails'

const result = (
	state: Partial<UseQueryResult<Schemas.AuditSummaryResponse>>,
): UseQueryResult<Schemas.AuditSummaryResponse> =>
	state as UseQueryResult<Schemas.AuditSummaryResponse>

describe('guardrailFigures', () => {
	it('reads the decisions, refused writes and the read-only share', () => {
		const figures = guardrailFigures(
			result({
				data: {
					approvals_decided: 12,
					approvals_rejected: 3,
					approvals_pending_created: 20,
					runs_total: 40,
					runs_read_only: 10,
				},
			}),
		)
		expect(figures.map((figure) => [figure.value, figure.label])).toEqual([
			['12', 'décisions'],
			['3', 'écritures refusées'],
			[
				'10 / 40',
				expect.stringMatching(/^exécutions en lecture seule \(25\s?%\)$/),
			],
		])
	})

	it('uses the singular and skips the percent without runs', () => {
		const figures = guardrailFigures(
			result({
				data: {
					approvals_decided: 1,
					approvals_rejected: 1,
					approvals_pending_created: 0,
					runs_total: 0,
					runs_read_only: 0,
				},
			}),
		)
		expect(figures.map((figure) => figure.label)).toEqual([
			'décision',
			'écriture refusée',
			'exécution en lecture seule',
		])
	})

	it('shows placeholders while loading or when unavailable', () => {
		expect(guardrailFigures(result({ isError: false }))[0]?.value).toBe('…')
		expect(guardrailFigures(result({ isError: true }))[2]?.value).toBe('–')
	})
})
