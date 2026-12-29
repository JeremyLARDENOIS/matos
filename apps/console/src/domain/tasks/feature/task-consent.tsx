import { useState } from 'react'
import {
	useApprovals,
	useDecideApproval,
} from '#/domain/approvals/hooks/use-approvals'
import {
	type Approval,
	type DecisionOutcome,
	decisionOutcome,
	describeDecideError,
	isExpiredApproval,
} from '#/domain/approvals/model'
import { useRefreshCard } from '#/domain/tasks/hooks/use-agent-run'
import { ConsentCard } from '#/domain/tasks/ui/consent-card'

/** Les décisions en attente sur cette tâche ; le panneau Détails en tient le compte. */
export function useTaskConsents(cardId: string): Approval[] {
	const query = useApprovals('pending')
	return (query.data?.items ?? []).filter(
		(approval) => approval.card_id === cardId && !isExpiredApproval(approval),
	)
}

/** Les demandes d'accord d'un agent sur cette tâche, avec la décision. */
export function TaskConsent({ cardId }: { cardId: string }) {
	const consents = useTaskConsents(cardId)
	const decide = useDecideApproval()
	const refreshCard = useRefreshCard()
	const [outcome, setOutcome] = useState<DecisionOutcome | null>(null)
	const [error, setError] = useState<string | null>(null)
	if (consents.length === 0 && !outcome && !error) return null

	return (
		<section aria-label="Décisions demandées" className="grid gap-3 pl-[50px]">
			{outcome ? (
				<output className="squircle block rounded-md border bg-card px-3 py-2 text-[13px]">
					{outcome.message}
				</output>
			) : null}
			{error ? (
				<p
					role="alert"
					className="squircle m-0 rounded-md border border-destructive/50 px-3 py-2 text-[13px] text-destructive"
				>
					{error}
				</p>
			) : null}
			{consents.map((approval) => (
				<ConsentCard
					key={approval.id}
					approval={approval}
					busy={decide.isPending}
					onDecide={(id, decision) => {
						setOutcome(null)
						setError(null)
						decide.mutate(
							{ path: { approval_id: id }, body: { decision } },
							{
								onSuccess: (decided) => {
									setOutcome(decisionOutcome(decision, decided))
									void refreshCard()
								},
								onError: (failure) => setError(describeDecideError(failure)),
							},
						)
					}}
				/>
			))}
		</section>
	)
}
