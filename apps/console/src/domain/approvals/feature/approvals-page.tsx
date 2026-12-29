import { useState } from 'react'
import { useTeamAgents } from '#/domain/agent-team/hooks/use-team-agents'
import { EnvelopesSection } from '#/domain/approvals/feature/envelopes-section'
import {
	useApprovals,
	useCreateEnvelope,
	useDecideApproval,
} from '#/domain/approvals/hooks/use-approvals'
import {
	authorizeTarget,
	type DecisionOutcome,
	decisionOutcome,
	describeDecideError,
	describeEnvelopeError,
	ENVELOPE_DURATIONS,
	isExpiredApproval,
	recentlyDecided,
} from '#/domain/approvals/model'
import { ApprovalsView } from '#/domain/approvals/ui/approvals-view'
import { shortName } from '#/lib/agent-name'

export function ApprovalsPage() {
	const [decideError, setDecideError] = useState<string | null>(null)
	const [outcome, setOutcome] = useState<DecisionOutcome | null>(null)
	const pendingQuery = useApprovals('pending')
	const allQuery = useApprovals()
	const agents = useTeamAgents(false).data?.items
	const decide = useDecideApproval()
	const createEnvelope = useCreateEnvelope()
	const [envelopeNotice, setEnvelopeNotice] = useState<string | null>(null)

	const reset = () => {
		setDecideError(null)
		setOutcome(null)
		setEnvelopeNotice(null)
	}

	return (
		<ApprovalsView
			envelopes={<EnvelopesSection notice={envelopeNotice} />}
			pending={{
				approvals: (pendingQuery.data?.items ?? []).filter(
					(a) => a.status === 'pending' && !isExpiredApproval(a),
				),
				loading: pendingQuery.isPending,
				error: pendingQuery.isError,
				onRetry: () => void pendingQuery.refetch(),
			}}
			decided={{
				approvals: recentlyDecided(allQuery.data?.items ?? []),
				loading: allQuery.isPending,
				error: allQuery.isError,
				onRetry: () => void allQuery.refetch(),
			}}
			outcome={outcome}
			decideError={decideError}
			busyId={
				decide.isPending ? (decide.variables?.path.approval_id ?? null) : null
			}
			requester={(id) => {
				const agent = id ? agents?.find((a) => a.id === id) : undefined
				return agent ? { name: shortName(agent.name), hue: agent.hue } : null
			}}
			onApproveAndAuthorize={async (approval, note, authorization) => {
				const target = authorizeTarget(approval)
				if (!target) return
				reset()
				const trimmed = note.trim()
				try {
					const decided = await decide.mutateAsync({
						path: { approval_id: approval.id },
						body: {
							decision: 'approve',
							...(trimmed ? { note: trimmed } : {}),
						},
					})
					setOutcome(decisionOutcome('approve', decided))
				} catch (error) {
					setDecideError(describeDecideError(error))
					return
				}
				try {
					await createEnvelope.mutateAsync({
						body: {
							agent_id: target.agentId,
							tools: [target.tool],
							max_calls: authorization.maxCalls,
							expires_in_minutes: authorization.expiresInMinutes,
						},
					})
					const duration =
						ENVELOPE_DURATIONS.find(
							(d) => d.minutes === authorization.expiresInMinutes,
						)?.label ?? `${authorization.expiresInMinutes} min`
					setEnvelopeNotice(
						`Pré-approbation créée : ${authorization.maxCalls} appels de ${target.tool} pendant ${duration}.`,
					)
				} catch (error) {
					setDecideError(
						`Demande approuvée, mais la pré-approbation n'a pas été créée : ${describeEnvelopeError(error)}`,
					)
				}
			}}
			onDecide={(id, decision, note) => {
				reset()
				const trimmed = note.trim()
				decide.mutate(
					{
						path: { approval_id: id },
						body: { decision, ...(trimmed ? { note: trimmed } : {}) },
					},
					{
						onSuccess: (decided) =>
							setOutcome(decisionOutcome(decision, decided)),
						onError: (error) => setDecideError(describeDecideError(error)),
					},
				)
			}}
		/>
	)
}
