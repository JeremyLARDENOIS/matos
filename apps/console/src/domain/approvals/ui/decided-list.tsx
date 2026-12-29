import { Link } from '@tanstack/react-router'
import { ChevronRight } from 'lucide-react'
import {
	type Approval,
	closedAt,
	formatWhen,
	isExpiredApproval,
	KIND_LABEL,
	STATUS_LABEL,
	STATUS_TONE,
} from '#/domain/approvals/model'
import {
	ApprovalDetail,
	ApprovalTarget,
} from '#/domain/approvals/ui/approval-detail'
import { eventWhen } from '#/domain/audit/model'
import { Pill } from '#/domain/audit/ui/pill'
import { taskPathId } from '#/domain/tasks/task-ids'

interface Props {
	approvals: ReadonlyArray<Approval>
	requesterName: (agentId: string | null | undefined) => string | null
}

function DecidedRow({
	approval: a,
	requester,
}: {
	approval: Approval
	requester: string | null
}) {
	const status = isExpiredApproval(a) ? 'expired' : a.status
	return (
		<li className="border-b">
			<details className="group">
				<summary className="flex cursor-pointer list-none flex-wrap items-center gap-x-3.5 gap-y-1 rounded-sm px-1 py-3 hover:bg-secondary/60 focus-visible:outline-2 focus-visible:outline-offset-[-2px] focus-visible:outline-ring [&::-webkit-details-marker]:hidden">
					<Pill tone={STATUS_TONE[status]} className="w-[76px]">
						{STATUS_LABEL[status]}
					</Pill>
					<span className="min-w-0 flex-[1_1_320px] text-[14px]">
						{a.title}
					</span>
					<span className="text-[13px] text-muted-foreground">
						{a.decided_by ?? 'Personne'}
					</span>
					<time
						dateTime={closedAt(a)}
						className="w-[60px] text-right text-[12.5px] text-muted-foreground"
					>
						{eventWhen(closedAt(a))}
					</time>
					<ChevronRight
						aria-hidden="true"
						className="size-3.5 shrink-0 text-muted-foreground transition-transform group-open:rotate-90 motion-reduce:transition-none"
					/>
				</summary>
				<div className="squircle mb-3.5 grid gap-2.5 rounded-md bg-tile px-3.5 py-3 text-[13px] md:ml-[90px]">
					<p className="m-0 text-muted-foreground">
						{KIND_LABEL[a.kind]}
						{requester ? ` · demandée par ${requester}` : ''}
						{` · ${STATUS_LABEL[status]}`}
						{a.decided_by ? ` par ${a.decided_by}` : ''}
						{` le ${formatWhen(closedAt(a))}`}
					</p>
					{a.decision_note ? (
						<p className="m-0">« {a.decision_note} »</p>
					) : null}
					<ApprovalTarget approval={a} />
					<ApprovalDetail approval={a} />
					{a.card_id ? (
						<Link
							to="/tasks/$taskId"
							params={{ taskId: taskPathId(a.card_id) }}
							aria-label={`Voir la tâche : ${a.title}`}
							className="w-fit text-link hover:text-foreground hover:underline"
						>
							Voir la tâche
						</Link>
					) : null}
				</div>
			</details>
		</li>
	)
}

export function DecidedList({ approvals, requesterName }: Props) {
	return (
		<ul
			aria-label="Approbations décidées"
			className="m-0 list-none border-t p-0"
		>
			{approvals.map((a) => (
				<DecidedRow
					key={a.id}
					approval={a}
					requester={requesterName(a.requested_by_agent_id)}
				/>
			))}
		</ul>
	)
}
