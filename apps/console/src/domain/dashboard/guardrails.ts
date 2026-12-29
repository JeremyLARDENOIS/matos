import type { UseQueryResult } from '@tanstack/react-query'
import type { ReactNode } from 'react'
import type { Schemas } from '#/api/api.client'
import { formatCount, formatPercent } from '#/lib/format'

export interface GuardrailFigure {
	value: ReactNode
	label: string
}

const LOADING = '…'
const UNAVAILABLE = '–'

const plural = (count: number, one: string, many: string) =>
	count > 1 ? many : one

export function readOnlyLabel(summary: Schemas.AuditSummaryResponse): string {
	const share =
		summary.runs_total > 0
			? ` (${formatPercent(summary.runs_read_only / summary.runs_total)})`
			: ''
	return `${plural(summary.runs_read_only, 'exécution en lecture seule', 'exécutions en lecture seule')}${share}`
}

export function guardrailFigures(
	query: UseQueryResult<Schemas.AuditSummaryResponse>,
): GuardrailFigure[] {
	const summary = query.data
	const placeholder = query.isError ? UNAVAILABLE : LOADING
	if (!summary)
		return [
			{ value: placeholder, label: 'décisions' },
			{ value: placeholder, label: 'écritures refusées' },
			{ value: placeholder, label: 'exécutions en lecture seule' },
		]
	return [
		{
			value: formatCount(summary.approvals_decided),
			label: plural(summary.approvals_decided, 'décision', 'décisions'),
		},
		{
			value: formatCount(summary.approvals_rejected),
			label: plural(
				summary.approvals_rejected,
				'écriture refusée',
				'écritures refusées',
			),
		},
		{
			value: `${formatCount(summary.runs_read_only)} / ${formatCount(summary.runs_total)}`,
			label: readOnlyLabel(summary),
		},
	]
}
