import { ChevronRight, CircleStop } from 'lucide-react'
import { useEffect, useState } from 'react'
import type { Schemas } from '#/api/api.client'
import { InlineAlert } from '#/components/layout/inline-alert'
import {
	useRefreshCard,
	useRunPolling,
} from '#/domain/tasks/hooks/use-agent-run'
import { useIsCancelling } from '#/domain/tasks/hooks/use-cancel-run'
import { useRunStream } from '#/domain/tasks/hooks/use-run-stream'
import { isActiveRun, runStatusLabel } from '#/domain/tasks/run-agent'
import { AgentTurn, StopButton, TurnHeader } from '#/domain/tasks/ui/agent-turn'
import {
	formatElapsed,
	groupLabel,
	toolBlocks,
} from '#/domain/tasks/ui/agent-turn-model'
import { RunCheckpoints } from '#/domain/tasks/ui/run-checkpoints'
import { useRealtimeState } from '#/hooks/use-realtime'
import { cn } from '#/lib/utils'

interface Agent {
	name: string
	hue: number
}

interface Props {
	runId: string
	agent: Agent
	onActiveChange: (active: boolean) => void
	onStop: () => void
	stopNotice: string | null
}

export function RunStatusPanel({
	runId,
	agent,
	onActiveChange,
	onStop,
	stopNotice,
}: Props) {
	const connected = useRealtimeState() === 'connected'
	const run = useRunPolling(runId, !connected)
	const refresh = useRefreshCard()
	const cancelling = useIsCancelling(runId)
	const status = run.data?.status
	const pausedReason = run.data?.paused_reason
	const active = status === undefined || isActiveRun(status)
	const finished = !active
	const stream = useRunStream(runId, active)

	useEffect(() => {
		if (finished) {
			refresh()
			onActiveChange(false)
		}
	}, [finished, refresh, onActiveChange])

	if (run.isError) {
		return (
			<InlineAlert tone="danger">
				Impossible de suivre l'exécution de l'agent.
			</InlineAlert>
		)
	}
	if (finished && run.data) {
		return (
			<ul className="m-0 list-none p-0">
				<RunDetails run={run.data} />
			</ul>
		)
	}
	if (finished) return null
	return (
		<div className="grid gap-2">
			<AgentTurn
				active
				events={stream.events}
				live={stream.live}
				avatar={agent}
				since={run.data?.started_at ?? run.data?.created_at}
				header={
					<TurnHeader
						agent={agent}
						active
						status={
							status
								? runStatusLabel(status, pausedReason)
								: 'Chargement de l’exécution…'
						}
						actions={
							<StopButton cancelling={cancelling} onStop={onStop} showLabel />
						}
					/>
				}
			/>
			{stopNotice ? (
				<InlineAlert tone="danger" className="ml-[50px]">
					{stopNotice}
				</InlineAlert>
			) : null}
		</div>
	)
}

/** Le rapport final est déjà publié dans le fil : on ne le répète pas. */
function withoutFinalReport<T extends { kind: string; seq: number }>(
	events: ReadonlyArray<T>,
): T[] {
	const lastTool = Math.max(
		-1,
		...events.filter((e) => e.kind !== 'assistant_text').map((e) => e.seq),
	)
	return events.filter((e) => e.kind !== 'assistant_text' || e.seq < lastTool)
}

export function RunDetails({
	run,
	inline = false,
}: {
	run: Schemas.RunResponse
	/** Dans la bulle d'un message : ni puce de liste ni retrait. */
	inline?: boolean
}) {
	const Wrapper = inline ? 'div' : 'li'
	const [open, setOpen] = useState(false)
	const [opened, setOpened] = useState(false)
	const stream = useRunStream(opened || inline ? run.id : null, false)
	const reason =
		(run.status === 'failed' || run.status === 'cancelled') && run.failure
			? run.failure
			: null
	const took =
		run.started_at && run.finished_at
			? formatElapsed(Date.parse(run.finished_at) - Date.parse(run.started_at))
			: null
	const details =
		run.status === 'succeeded'
			? withoutFinalReport(stream.events)
			: stream.events
	const tools = toolBlocks(details)
	const actions = tools.length > 0 ? groupLabel(tools) : null
	const toggle = () => {
		setOpen(!open)
		setOpened(true)
	}
	return (
		<Wrapper className={cn('grid gap-1.5', !inline && 'pl-[50px]')}>
			<div className="squircle overflow-hidden rounded-xl border bg-card">
				<button
					type="button"
					aria-expanded={open}
					onClick={toggle}
					className="flex min-h-11 w-full items-center gap-2.5 px-3.5 text-left text-[13px] font-medium outline-none hover:bg-tile/60 focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-ring"
				>
					<ChevronRight
						aria-hidden="true"
						className={cn(
							'size-3.5 shrink-0 text-muted-foreground transition-transform motion-reduce:transition-none',
							open && 'rotate-90',
						)}
					/>
					<span>{took ? `Travaillé pendant ${took}` : 'Détails du run'}</span>
					{actions ? (
						<span className="flex gap-1.5 font-normal text-muted-foreground">
							<span aria-hidden="true">·</span>
							<span>{actions}</span>
						</span>
					) : null}
					{run.status === 'succeeded' && took ? null : (
						<span className="ml-auto text-xs font-normal text-muted-foreground">
							{runStatusLabel(run.status, run.paused_reason)}
						</span>
					)}
				</button>
				{open ? (
					<div className="grid gap-3 border-t border-hairline px-3.5 pt-1 pb-3">
						{stream.loading ? (
							<p className="m-0 pt-2 text-[13px] text-muted-foreground">
								Chargement…
							</p>
						) : details.length === 0 ? (
							<p className="m-0 pt-2 text-[13px] text-muted-foreground">
								Aucun détail enregistré.
							</p>
						) : (
							<AgentTurn active={false} events={details} flat live="" />
						)}
						<RunCheckpoints
							runId={run.id}
							enabled
							cardId={run.card_id ?? null}
						/>
					</div>
				) : null}
			</div>
			{reason && run.status === 'failed' ? (
				<InlineAlert tone="danger">{reason}</InlineAlert>
			) : null}
			{reason && run.status === 'cancelled' ? (
				<InterruptedSeparator reason={reason} />
			) : null}
		</Wrapper>
	)
}

function InterruptedSeparator({ reason }: { reason: string }) {
	return (
		<div className="flex items-center gap-3 py-2 text-[13px] text-muted-foreground">
			<span aria-hidden="true" className="h-px flex-1 bg-border" />
			<span className="inline-flex items-center gap-1.5">
				<CircleStop aria-hidden="true" className="size-3.5" />
				<b className="font-semibold text-foreground">Run interrompu</b>
				<span aria-hidden="true">·</span>
				<span>{reason}</span>
			</span>
			<span aria-hidden="true" className="h-px flex-1 bg-border" />
		</div>
	)
}
