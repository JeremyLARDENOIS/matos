import { Link } from '@tanstack/react-router'
import { History, Shield } from 'lucide-react'
import type { ReactNode } from 'react'
import { EmptyState } from '#/components/layout/empty-state'
import { InlineAlert } from '#/components/layout/inline-alert'
import { Page } from '#/components/layout/page'
import { PageHeader } from '#/components/layout/page-header'
import { SectionTitle } from '#/components/layout/section-title'
import { Button } from '#/components/ui/button'
import type {
	Approval,
	Decision,
	DecisionOutcome,
} from '#/domain/approvals/model'
import { ApprovalCard } from '#/domain/approvals/ui/approval-card'
import type { Authorization } from '#/domain/approvals/ui/authorize-dialog'
import { DecidedList } from '#/domain/approvals/ui/decided-list'
import { taskPathId } from '#/domain/tasks/task-ids'

export interface Requester {
	name: string
	hue: number
}

export interface ListState {
	approvals: ReadonlyArray<Approval>
	loading: boolean
	error: boolean
	onRetry: () => void
}

interface Props {
	pending: ListState
	decided: ListState
	outcome: DecisionOutcome | null
	decideError: string | null
	busyId: string | null
	requester: (agentId: string | null | undefined) => Requester | null
	onDecide: (id: string, decision: Decision, note: string) => void
	onApproveAndAuthorize: (
		approval: Approval,
		note: string,
		authorization: Authorization,
	) => void
	envelopes: ReactNode
}

function ListStatus({
	state,
	failure,
	pendingLabel,
	children,
}: {
	state: ListState
	failure: string
	pendingLabel: string
	children: ReactNode
}) {
	if (state.error)
		return (
			<div className="grid justify-items-start gap-2">
				<InlineAlert tone="danger">{failure}</InlineAlert>
				<Button variant="outline" onClick={state.onRetry}>
					Réessayer
				</Button>
			</div>
		)
	if (state.loading)
		return (
			<output className="block py-4 text-[14px] text-muted-foreground">
				{pendingLabel}
			</output>
		)
	return children
}

export function ApprovalsView({
	pending,
	decided,
	outcome,
	decideError,
	busyId,
	requester,
	onDecide,
	onApproveAndAuthorize,
	envelopes,
}: Props) {
	return (
		<Page>
			<PageHeader
				title="Approbations"
				description="Les actions que la politique réserve à un humain. Ta décision est inscrite au journal d'audit."
			/>
			{outcome ? (
				<InlineAlert tone={outcome.tone} className="mb-4">
					{outcome.message}
					{outcome.cardId ? (
						<>
							{' '}
							<Link
								to="/tasks/$taskId"
								params={{ taskId: taskPathId(outcome.cardId) }}
								className="underline underline-offset-2"
							>
								Voir la tâche
							</Link>
						</>
					) : null}
				</InlineAlert>
			) : null}
			{decideError ? (
				<InlineAlert tone="danger" className="mb-4">
					{decideError}
				</InlineAlert>
			) : null}
			<div className="flex flex-col gap-11">
				<section aria-labelledby="approvals-pending">
					<SectionTitle
						id="approvals-pending"
						title="En attente"
						description={
							pending.loading || pending.error
								? undefined
								: String(pending.approvals.length)
						}
					/>
					<ListStatus
						state={pending}
						failure="Impossible de charger les approbations."
						pendingLabel="Chargement des approbations…"
					>
						{pending.approvals.length === 0 ? (
							<EmptyState
								icon={Shield}
								title="Aucune approbation en attente"
								description="Quand un agent demande une validation avant d'agir (envoi externe, écriture, dépense), elle apparaît ici."
							/>
						) : (
							<div className="flex flex-col gap-3.5">
								{pending.approvals.map((a) => {
									const who = requester(a.requested_by_agent_id)
									return (
										<ApprovalCard
											key={a.id}
											approval={a}
											requester={who?.name ?? null}
											hue={who?.hue}
											taskLink
											busy={busyId === a.id}
											onDecide={onDecide}
											onApproveAndAuthorize={onApproveAndAuthorize}
										/>
									)
								})}
							</div>
						)}
					</ListStatus>
				</section>
				<section aria-labelledby="approvals-decided">
					<SectionTitle
						id="approvals-decided"
						title="Décidées"
						description="Les 7 derniers jours."
					/>
					<ListStatus
						state={decided}
						failure="Impossible de charger les décisions."
						pendingLabel="Chargement des décisions…"
					>
						{decided.approvals.length === 0 ? (
							<EmptyState
								icon={History}
								title="Aucune décision ces 7 derniers jours"
								description="Les demandes approuvées, refusées ou expirées apparaissent ici."
								className="py-8"
							/>
						) : (
							<DecidedList
								approvals={decided.approvals}
								requesterName={(id) => requester(id)?.name ?? null}
							/>
						)}
					</ListStatus>
				</section>
				{envelopes}
			</div>
		</Page>
	)
}
