import type { UseQueryResult } from '@tanstack/react-query'
import type { Schemas } from '#/api/api.client'
import type { Indicator } from '#/domain/metrics/ui/indicators'

const MINUTE = 60
const HOUR = 60 * MINUTE
const DAY = 24 * HOUR

export function formatDelay(seconds: number): string {
	if (seconds < MINUTE) return `${Math.round(seconds)} s`
	if (seconds < HOUR) return `${Math.round(seconds / MINUTE)} min`
	if (seconds < DAY) {
		const hours = Math.floor(seconds / HOUR)
		const minutes = Math.round((seconds % HOUR) / MINUTE)
		return minutes === 0
			? `${hours} h`
			: `${hours} h ${String(minutes).padStart(2, '0')}`
	}
	const days = Math.floor(seconds / DAY)
	const hours = Math.round((seconds % DAY) / HOUR)
	return hours === 0 ? `${days} j` : `${days} j ${hours} h`
}

const LABELS = [
	'Tâches terminées',
	'Cartes proposées',
	'Délai avant décision',
] as const

export function cardFlowIndicators(
	flow: UseQueryResult<Schemas.CardFlowResponse>,
): Indicator[] {
	if (!flow.data) {
		const sub = flow.isError ? 'Indisponible' : 'Chargement…'
		return LABELS.map((label) => ({ label, value: '—', sub }))
	}
	const data = flow.data
	const delay = data.decision_delay_median_seconds
	return [
		{
			label: LABELS[0],
			value: String(data.finished),
			sub: `dont ${data.finished_first_time} validées du premier coup`,
		},
		{
			label: LABELS[1],
			value: String(data.proposed),
			sub: `${data.proposed_validated} validées, ${data.proposed_rejected} rejetées`,
		},
		{
			label: LABELS[2],
			value: delay == null ? '—' : formatDelay(delay),
			sub:
				delay == null
					? 'Aucune décision sur la période'
					: 'médiane, proposition → humain',
		},
	]
}
