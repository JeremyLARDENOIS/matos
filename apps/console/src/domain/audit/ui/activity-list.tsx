import { Link } from '@tanstack/react-router'
import { ChevronRight } from 'lucide-react'
import type { ReactNode } from 'react'
import { PixelCrab } from '#/components/brand/pixel-crab'
import {
	type AuditEvent,
	eventActsFor,
	eventCost,
	eventDecision,
	eventReason,
	eventResource,
	eventWhen,
	initials,
	SEVERITIES,
	subjectOf,
} from '#/domain/audit/model'
import { HumanAvatar } from '#/domain/audit/ui/avatar'
import { Pill } from '#/domain/audit/ui/pill'
import { EmptyNote } from '#/domain/audit/ui/rows'
import { formatCost } from '#/domain/dashboard/format'
import { useMoney } from '#/domain/organization/hooks/use-money'
import { taskPathId } from '#/domain/tasks/task-ids'
import { shortName } from '#/lib/agent-name'
import { formatDateTimeSeconds } from '#/lib/format'

interface Props {
	events: ReadonlyArray<AuditEvent>
	hueOf: (id: string | null | undefined, name: string) => number
}

function Actor({ event, hueOf }: { event: AuditEvent } & Pick<Props, 'hueOf'>) {
	const { actor } = event
	if (actor.kind === 'agent')
		return (
			<>
				<PixelCrab hue={hueOf(actor.id, actor.name)} className="shrink-0" />
				<span className="truncate">{shortName(actor.name)}</span>
			</>
		)
	return (
		<>
			<HumanAvatar
				initials={actor.kind === 'system' ? 'SY' : initials(actor.name)}
				size={20}
			/>
			<span className="truncate">{actor.name}</span>
		</>
	)
}

function Fact({ label, children }: { label: string; children: ReactNode }) {
	return (
		<div className="min-w-0">
			<dt className="text-muted-foreground">{label}</dt>
			<dd className="m-0 break-words">{children}</dd>
		</div>
	)
}

function ActivityRow({
	event,
	hueOf,
}: { event: AuditEvent } & Pick<Props, 'hueOf'>) {
	const money = useMoney()
	const severity = SEVERITIES[event.severity]
	const decision = eventDecision(event)
	const cost = eventCost(event)
	const resource = eventResource(event)
	const actsFor = eventActsFor(event)
	const reason = eventReason(event)
	return (
		<li className="border-b">
			<details className="group">
				<summary className="flex cursor-pointer list-none flex-wrap items-center gap-x-3.5 gap-y-1.5 rounded-sm px-1 py-3 hover:bg-secondary/60 focus-visible:outline-2 focus-visible:outline-offset-[-2px] focus-visible:outline-ring [&::-webkit-details-marker]:hidden">
					<time
						dateTime={event.occurred_at}
						title={formatDateTimeSeconds(event.occurred_at)}
						className="w-[60px] font-mono text-[12px] text-muted-foreground"
					>
						{eventWhen(event.occurred_at)}
					</time>
					<Pill tone={severity.tone} className="w-24">
						{severity.label}
					</Pill>
					<span className="inline-flex w-[130px] min-w-0 items-center gap-1.5 text-[13px]">
						<Actor event={event} hueOf={hueOf} />
					</span>
					<span className="min-w-[220px] flex-[1_1_300px]">
						<span className="block text-[14px] leading-[1.4]">
							{event.summary}
						</span>
						<span className="mt-0.5 block font-mono text-[11.5px] leading-[1.4] [overflow-wrap:anywhere] text-muted-foreground">
							{event.type}
							{resource ? ` → ${resource}` : ''}
						</span>
					</span>
					{decision ? (
						<Pill tone={decision.tone} className="rounded-sm">
							{decision.label}
						</Pill>
					) : null}
					<span className="figures w-14 text-right text-[12.5px] text-muted-foreground">
						{cost === null ? '—' : formatCost(cost, money)}
					</span>
					<ChevronRight
						aria-hidden="true"
						className="size-3.5 shrink-0 text-muted-foreground transition-transform group-open:rotate-90 motion-reduce:transition-none"
					/>
				</summary>
				<dl className="m-0 mb-3.5 ml-1 grid grid-cols-[repeat(auto-fit,minmax(200px,1fr))] gap-x-5 gap-y-2.5 squircle rounded-md bg-tile px-3.5 py-3 text-[12.5px] md:ml-[74px]">
					<Fact label="Sujet">
						<span className="font-mono">{subjectOf(event.actor)}</span>
					</Fact>
					{actsFor ? (
						<Fact label="Agit pour">
							<span className="font-mono">user:{actsFor} (act)</span>
						</Fact>
					) : null}
					{reason ? <Fact label="Motif">{reason}</Fact> : null}
					<Fact label="Quand">{formatDateTimeSeconds(event.occurred_at)}</Fact>
					{event.card_id ? (
						<Fact label="Tâche">
							<Link
								to="/tasks/$taskId"
								params={{ taskId: taskPathId(event.card_id) }}
								className="text-link hover:text-foreground hover:underline"
							>
								Voir la tâche
							</Link>
						</Fact>
					) : null}
				</dl>
			</details>
		</li>
	)
}

export function ActivityList({ events, hueOf }: Props) {
	if (events.length === 0)
		return (
			<EmptyNote title="Aucun événement">
				Le journal se remplit au fil des actions des agents et des membres.
			</EmptyNote>
		)
	return (
		<ol aria-label="Journal" className="m-0 list-none border-t p-0">
			{events.map((event) => (
				<ActivityRow key={event.id} event={event} hueOf={hueOf} />
			))}
		</ol>
	)
}
