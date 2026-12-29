import { Link } from '@tanstack/react-router'
import {
	eventTime,
	type SourceEvent,
	type SourceEventStatus,
} from '#/domain/sources/model'
import { taskPathId } from '#/domain/tasks/task-ids'
import { formatDateTimeSeconds } from '#/lib/format'
import { cn } from '#/lib/utils'

const OUTCOME: Record<SourceEventStatus, { label: string; tone: string }> = {
	received: {
		label: 'Reçu',
		tone: 'bg-signal-running-soft text-link',
	},
	card_created: {
		label: 'Traité',
		tone: 'bg-signal-success-soft text-signal-success',
	},
	ignored: {
		label: 'Ignoré',
		tone: 'bg-signal-neutral-soft text-foreground/80',
	},
	failed: {
		label: 'En échec',
		tone: 'bg-signal-danger-soft text-signal-danger-ink',
	},
}

const LINK = 'text-link hover:text-foreground'

interface Props {
	events: ReadonlyArray<SourceEvent>
	sourceName: (sourceId: string) => string
	now?: Date
}

export function LatestEvents({ events, sourceName, now }: Props) {
	return (
		<ul className="m-0 list-none border-t p-0">
			{events.map((event) => {
				const outcome = OUTCOME[event.status]
				return (
					<li
						key={event.id}
						className="flex flex-wrap items-center gap-x-3.5 gap-y-1 border-b px-1 py-2.5"
					>
						<time
							dateTime={event.received_at}
							title={formatDateTimeSeconds(event.received_at)}
							className="w-12 font-mono text-[12px] text-muted-foreground tabular-nums"
						>
							{eventTime(event.received_at, now)}
						</time>
						<span className="w-[150px] truncate text-[13px] text-foreground/80">
							{sourceName(event.source_id)}
						</span>
						<span className="min-w-0 flex-[1_1_300px] text-[14px] [overflow-wrap:anywhere]">
							{event.summary || '—'}
							{event.status === 'failed' && event.error ? (
								<span className="block text-[12.5px] text-muted-foreground">
									{event.error}
								</span>
							) : null}
						</span>
						<span
							className={cn(
								'rounded-full px-2 py-0.5 text-[11.5px] font-semibold whitespace-nowrap',
								outcome.tone,
							)}
						>
							{outcome.label}
						</span>
						<span className="w-[84px] text-right text-[13px]">
							{event.card_id ? (
								<Link
									to="/tasks/$taskId"
									params={{ taskId: taskPathId(event.card_id) }}
									className={LINK}
								>
									Voir la tâche
								</Link>
							) : event.status === 'failed' ? (
								<Link
									to="/sources/$sourceId/{-$tab}"
									params={{ sourceId: event.source_id, tab: 'evenements' }}
									className={LINK}
								>
									Détails
								</Link>
							) : null}
						</span>
					</li>
				)
			})}
		</ul>
	)
}
