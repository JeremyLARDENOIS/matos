import { RotateCcw } from 'lucide-react'
import type { ReactNode } from 'react'
import { Button } from '#/components/ui/button'
import {
	cliLabel,
	type RunnerSession,
	sessionStatusLabel,
} from '#/domain/runners/runner-model'

interface Props {
	session: RunnerSession
	agentName: string
	/** Un tour est en cours : la session ne peut pas être close. */
	locked: boolean
	busy: boolean
	onStartOver: () => void
}

function Item({ label, children }: { label: string; children: ReactNode }) {
	return (
		<span className="flex min-w-0 items-center gap-1.5">
			<span className="text-faint">{label}</span>
			<span className="min-w-0 [overflow-wrap:anywhere]">{children}</span>
		</span>
	)
}

/**
 * La session de la tâche sur un runner : où l'agent travaille, avec quel
 * CLI, sur quelle branche ; et l'action pour repartir de zéro.
 */
export function SessionBlock({
	session,
	agentName,
	locked,
	busy,
	onStartOver,
}: Props) {
	return (
		<section
			aria-label="Session"
			className="ml-[30px] flex min-w-0 flex-wrap items-center gap-x-4 gap-y-1 rounded-md border bg-card px-3 py-1.5 text-[13px] text-muted-foreground"
		>
			<Item label="Session">{sessionStatusLabel(session.status)}</Item>
			<Item label="Agent">{agentName}</Item>
			<Item label="Runner">
				<span className="font-mono text-[12px]">{session.runner_id}</span>
			</Item>
			<Item label="CLI">{cliLabel(session.harness)}</Item>
			<Item label="Branche">
				<span className="font-mono text-[12px]">{session.branch}</span>
			</Item>
			<Button
				type="button"
				variant="outline"
				size="sm"
				className="ml-auto"
				disabled={locked || busy}
				title={
					locked
						? "Un tour est en cours : interromps-le d'abord"
						: 'Clore la session : le prochain tour repart avec une copie et une branche neuves'
				}
				onClick={onStartOver}
			>
				<RotateCcw aria-hidden="true" />
				Repartir de zéro
			</Button>
		</section>
	)
}
