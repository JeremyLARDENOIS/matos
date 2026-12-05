import { useState } from 'react'
import { ConfirmDialog } from '#/domain/routines/ui/confirm-dialog'
import { activeSessionOf } from '#/domain/runners/runner-model'
import {
	closeSessionError,
	integrateSessionError,
	reviewSessionError,
	useCardSessions,
	useCloseSession,
	useIntegrateSession,
	useReviewSession,
} from '#/domain/tasks/hooks/use-card-sessions'
import {
	type IntegrateChoice,
	IntegrateDialog,
} from '#/domain/tasks/ui/integrate-dialog'
import { SessionBlock } from '#/domain/tasks/ui/session-block'

interface Props {
	cardId: string
	/** L'agent assigné : sa session passe avant celles des autres agents. */
	agentId: string | null
	agentName: (agentId: string) => string
	/** Un tour de la tâche est en cours. */
	running: boolean
	notify: (message: string) => void
}

/** La session active de la tâche sur un runner, s'il y en a une. */
export function TaskSession({
	cardId,
	agentId,
	agentName,
	running,
	notify,
}: Props) {
	const sessions = useCardSessions(cardId)
	const close = useCloseSession()
	const integrate = useIntegrateSession()
	const review = useReviewSession()
	const [confirm, setConfirm] = useState(false)
	const [choosing, setChoosing] = useState(false)
	const session = activeSessionOf(sessions.data?.items ?? [], agentId)
	if (!session) return null

	const integrateWith = ({ mode, targetBranch }: IntegrateChoice) =>
		integrate.mutate(
			{ cardId, sessionId: session.id, mode, targetBranch },
			{
				onSuccess: () =>
					notify(
						'Intégration demandée : le runner répond dans la tâche, par un commentaire',
					),
				onError: (error) => notify(integrateSessionError(error)),
			},
		)

	const reviewNow = () =>
		review.mutate(
			{ cardId, sessionId: session.id },
			{
				onSuccess: () =>
					notify(
						'Relecture demandée : le verdict arrive dans la tâche, par un commentaire',
					),
				onError: (error) => notify(reviewSessionError(error)),
			},
		)

	const startOver = () =>
		close.mutate(
			{ cardId, sessionId: session.id },
			{
				onSuccess: () =>
					notify(
						'Session close : le prochain tour repart avec une copie et une branche neuves',
					),
				onError: (error) => notify(closeSessionError(error)),
			},
		)

	return (
		<>
			<SessionBlock
				session={session}
				agentName={agentName(session.agent_id)}
				locked={running}
				busy={close.isPending}
				onStartOver={() => setConfirm(true)}
				integrating={integrate.isPending}
				onIntegrate={() => setChoosing(true)}
				reviewing={review.isPending}
				onReview={reviewNow}
			/>
			<IntegrateDialog
				open={choosing}
				branch={session.branch}
				runnerId={session.runner_id}
				initial={{
					mode:
						session.integration.mode === 'direct' ? 'direct' : 'pull_request',
					targetBranch: session.integration.target_branch ?? '',
				}}
				onOpenChange={setChoosing}
				onConfirm={integrateWith}
			/>
			<ConfirmDialog
				open={confirm}
				title="Repartir de zéro ?"
				description={`La session sur ${session.runner_id} est close. Le prochain tour ouvre une nouvelle session, avec une nouvelle copie du dépôt et une nouvelle branche ; le CLI ne garde rien du travail précédent. La branche ${session.branch} reste sur le runner.`}
				confirmLabel="Repartir de zéro"
				onOpenChange={setConfirm}
				onConfirm={startOver}
			/>
		</>
	)
}
