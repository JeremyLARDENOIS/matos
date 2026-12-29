import type { Schemas } from '#/api/api.client'
import { InlineAlert } from '#/components/layout/inline-alert'
import { StatusBadge, type StatusTone } from '#/components/layout/status-badge'
import { runStatusLabel } from '#/domain/transcripts/model'

const TONES: Record<Schemas.RunStatusResponse, StatusTone> = {
	queued: 'neutral',
	running: 'running',
	paused: 'attention',
	succeeded: 'success',
	failed: 'danger',
	cancelled: 'neutral',
}

interface Props {
	run: Schemas.RunResponse | undefined
	error: boolean
}

export function RunStatus({ run, error }: Props) {
	if (error) {
		return (
			<InlineAlert tone="danger">
				Impossible de suivre l'analyse du transcript.
			</InlineAlert>
		)
	}
	if (!run) {
		return (
			<output className="text-[13px] text-muted-foreground">Chargement…</output>
		)
	}
	return (
		<div className="grid gap-2">
			<output className="flex items-center gap-2 text-[13px]">
				<StatusBadge
					tone={TONES[run.status]}
					label={runStatusLabel(run.status)}
				/>
			</output>
			{run.status === 'failed' && run.failure ? (
				<InlineAlert tone="danger">{run.failure}</InlineAlert>
			) : null}
		</div>
	)
}
