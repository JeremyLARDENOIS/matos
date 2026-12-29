import { Link } from '@tanstack/react-router'
import type { Schemas } from '#/api/api.client'
import { DetailSection } from '#/domain/agent-team/ui/panel'
import { Sev, type SevTone } from '#/domain/agent-team/ui/sev'
import { relativeAge } from '#/domain/dashboard/format'
import { shortTaskId, taskPathId } from '#/domain/tasks/task-ids'
import { cn } from '#/lib/utils'

interface Props {
	run: Schemas.ActiveRunResponse
}

const STATUS: Record<
	Schemas.RunStatusResponse,
	{ label: string; tone: SevTone }
> = {
	queued: { label: 'en attente', tone: 'info' },
	running: { label: 'en cours', tone: 'vio' },
	paused: { label: 'en pause', tone: 'warn' },
	succeeded: { label: 'réussie', tone: 'ok' },
	failed: { label: 'échouée', tone: 'crit' },
	cancelled: { label: 'annulée', tone: 'info' },
}

export function CurrentRun({ run: active }: Props) {
	const { run, steps_done, steps_total, current_step } = active
	const status = STATUS[run.status]
	const title = run.title ?? run.transcript_title ?? 'Exécution'
	const position = Math.min(steps_done + 1, steps_total)
	const step = run.status === 'running' ? current_step : undefined
	return (
		<DetailSection title="Exécution en cours">
			<div className="flex flex-col gap-2">
				<div className="flex min-w-0 flex-wrap items-center gap-x-3 gap-y-2">
					<Sev tone={status.tone} className="px-2.5 py-0.5 text-xs">
						{status.label}
					</Sev>
					{run.card_id ? (
						<Link
							to="/tasks/$taskId"
							params={{ taskId: taskPathId(run.card_id) }}
							className="flex min-w-0 flex-1 items-baseline gap-2 text-[14px] font-medium hover:underline"
						>
							<span className="truncate">{title}</span>
							<span className="font-mono text-[13px] font-normal text-muted-foreground">
								{shortTaskId(run.card_id)}
							</span>
						</Link>
					) : (
						<span className="min-w-0 flex-1 truncate text-[14px] font-medium">
							{title}
						</span>
					)}
					<span className="whitespace-nowrap text-muted-foreground">
						{relativeAge(run.started_at ?? run.created_at)}
					</span>
				</div>
				{steps_total > 0 ? (
					<>
						<div aria-hidden="true" className="flex h-1.5 gap-0.5">
							{Array.from({ length: steps_total }, (_, index) => index).map(
								(index) => (
									<span
										key={index}
										className={cn(
											'flex-1 rounded-full',
											index < steps_done
												? 'bg-primary'
												: index === steps_done
													? 'bg-primary/45'
													: 'bg-foreground/10',
										)}
									/>
								),
							)}
						</div>
						<p className="m-0 text-[12.5px] text-muted-foreground">
							Étape {position} sur {steps_total}
							{step ? ` · ${step.agent ?? step.kind}` : ''}
						</p>
					</>
				) : null}
			</div>
		</DetailSection>
	)
}
