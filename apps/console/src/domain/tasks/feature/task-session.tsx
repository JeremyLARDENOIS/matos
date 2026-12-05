import { useState } from 'react'
import { ConfirmDialog } from '#/domain/routines/ui/confirm-dialog'
import { activeSessionOf } from '#/domain/runners/runner-model'
import {
	closeSessionError,
	useCardSessions,
	useCloseSession,
} from '#/domain/tasks/hooks/use-card-sessions'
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
	const [confirm, setConfirm] = useState(false)
	const session = activeSessionOf(sessions.data?.items ?? [], agentId)
	if (!session) return null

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
