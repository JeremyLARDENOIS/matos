import { Link } from '@tanstack/react-router'
import { Shield } from 'lucide-react'
import { useId, useState } from 'react'
import { PixelCrab } from '#/components/brand/pixel-crab'
import { Button } from '#/components/ui/button'
import { hueOf } from '#/domain/agent-team/agent-identity'
import {
	type Approval,
	authorizeTarget,
	type Decision,
	expiryLabel,
	formatWhen,
	isExpiredApproval,
	issuesOf,
	KIND_LABEL,
	ON_APPROVE_EFFECT,
	planOf,
	STATUS_LABEL,
	STATUS_TONE,
} from '#/domain/approvals/model'
import {
	ApprovalDetail,
	ApprovalTarget,
} from '#/domain/approvals/ui/approval-detail'
import {
	type Authorization,
	AuthorizeDialog,
} from '#/domain/approvals/ui/authorize-dialog'
import { Pill } from '#/domain/audit/ui/pill'
import { shortTaskId, taskPathId } from '#/domain/tasks/task-ids'

export type { Decision }

interface Props {
	approval: Approval
	requester: string | null
	/** Teinte du crabe du demandeur ; dérivée de son nom par défaut. */
	hue?: number
	/** Montre « Voir la tâche » ; inutile dans le fil de la tâche elle-même. */
	taskLink?: boolean
	busy: boolean
	onDecide: (id: string, decision: Decision, note: string) => void
	onApproveAndAuthorize?: (
		approval: Approval,
		note: string,
		authorization: Authorization,
	) => void
}

export function ApprovalCard({
	approval: a,
	requester,
	hue,
	taskLink = false,
	busy,
	onDecide,
	onApproveAndAuthorize,
}: Props) {
	const [note, setNote] = useState('')
	const noteId = useId()
	const expired = isExpiredApproval(a)
	const pending = a.status === 'pending' && !expired
	const target = authorizeTarget(a)
	const status = expired ? 'expired' : a.status
	const approveLabel = planOf(a)
		? 'Appliquer'
		: issuesOf(a)
			? 'Ouvrir les issues'
			: 'Approuver'

	return (
		<article
			aria-label={a.title}
			className="squircle rounded-xl border bg-card px-5 py-4 md:px-4"
		>
			<div className="flex flex-wrap items-start gap-3.5">
				<span className="squircle flex size-10 flex-none items-center justify-center rounded-md bg-tile">
					{requester ? (
						<PixelCrab hue={hue ?? hueOf(requester)} />
					) : (
						<Shield
							aria-hidden="true"
							className="size-4 text-muted-foreground"
						/>
					)}
				</span>
				<div className="min-w-0 flex-[1_1_320px]">
					<p className="m-0 text-[12.5px] text-muted-foreground">
						{requester ? `${requester} demande · ` : ''}
						{KIND_LABEL[a.kind]}
						{a.card_id ? ` · Tâche ${shortTaskId(a.card_id)}` : ''}
						{` · ${formatWhen(a.created_at)}`}
					</p>
					<h3 className="m-0 mt-1 text-[17px] leading-[1.35] font-semibold tracking-[-0.02em]">
						{a.title}
					</h3>
				</div>
				{pending ? (
					<Pill tone="warn">{expiryLabel(a.expires_at)}</Pill>
				) : (
					<Pill tone={STATUS_TONE[status]}>{STATUS_LABEL[status]}</Pill>
				)}
			</div>
			<div className="mt-4 grid gap-3 md:ml-[54px]">
				<ApprovalDetail approval={a} />
				{pending ? (
					<>
						<div className="squircle flex flex-wrap gap-x-5 gap-y-2 rounded-md bg-tile px-3.5 py-3 text-[13px]">
							<ApprovalTarget approval={a} />
							<span>
								<span className="text-muted-foreground">Si tu approuves</span>{' '}
								{ON_APPROVE_EFFECT[a.on_approve]}
							</span>
						</div>
						<label
							htmlFor={noteId}
							className="grid gap-1 text-[12.5px] text-muted-foreground"
						>
							Note (optionnelle)
							<textarea
								id={noteId}
								rows={2}
								value={note}
								onChange={(event) => setNote(event.target.value)}
								className="squircle rounded-sm border bg-background px-[9px] py-1.5 text-[13px] text-foreground outline-none focus-visible:border-ring focus-visible:ring-[3px] focus-visible:ring-ring/25"
							/>
						</label>
						<div className="flex flex-wrap items-center gap-2">
							<Button
								type="button"
								disabled={busy}
								aria-label={`${approveLabel} : ${a.title}`}
								onClick={() => onDecide(a.id, 'approve', note)}
							>
								{approveLabel}
							</Button>
							<Button
								type="button"
								variant="outline"
								disabled={busy}
								aria-label={`Refuser : ${a.title}`}
								onClick={() => onDecide(a.id, 'reject', note)}
							>
								Refuser
							</Button>
							{target && onApproveAndAuthorize ? (
								<AuthorizeDialog
									title={a.title}
									target={target}
									busy={busy}
									onConfirm={(authorization) =>
										onApproveAndAuthorize(a, note, authorization)
									}
								/>
							) : null}
							{taskLink && a.card_id ? (
								<Link
									to="/tasks/$taskId"
									params={{ taskId: taskPathId(a.card_id) }}
									aria-label={`Voir la tâche : ${a.title}`}
									className="inline-flex min-h-9 items-center rounded-sm px-3 text-[14px] text-link hover:text-foreground focus-visible:outline-2 focus-visible:outline-ring"
								>
									Voir la tâche
								</Link>
							) : null}
						</div>
					</>
				) : (
					<p className="m-0 text-[13px] text-muted-foreground">
						{STATUS_LABEL[status]}
						{expired && a.status === 'pending'
							? ` le ${formatWhen(a.expires_at)} : plus aucune décision possible`
							: ''}
						{a.decided_by ? ` par ${a.decided_by}` : ''}
						{a.decided_at ? ` le ${formatWhen(a.decided_at)}` : ''}
						{a.decision_note ? (
							<span className="mt-1 block text-foreground">
								« {a.decision_note} »
							</span>
						) : null}
					</p>
				)}
			</div>
		</article>
	)
}
