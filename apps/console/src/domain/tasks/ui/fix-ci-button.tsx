import { Wrench } from 'lucide-react'
import { Button } from '#/components/ui/button'
import { useFixCardCi } from '#/domain/tasks/hooks/use-agent-run'
import { describeRunError } from '#/domain/tasks/run-agent'

const REFUSALS: Readonly<Record<string, string>> = {
	no_pull_request: 'La pull request de la tâche est fermée ou introuvable.',
	no_failing_check: "Aucun check n'échoue sur la pull request.",
}

/** Le message d'un refus de « Corriger la CI ». */
export function fixCiMessage(error: unknown): string {
	const code = (error as { code?: string } | null)?.code
	return (
		(code ? REFUSALS[code] : undefined) ??
		describeRunError(error, { allowWrites: true }).message
	)
}

interface Props {
	cardId: string
	onStarted: (runId: string) => void
	onError: (message: string) => void
}

/** Relance l'agent sur la branche de la pull request avec le journal des checks en échec. */
export function FixCiButton({ cardId, onStarted, onError }: Props) {
	const fix = useFixCardCi()
	return (
		<Button
			variant="outline"
			size="sm"
			disabled={fix.isPending}
			onClick={() =>
				fix.mutate(
					{ path: { card_id: cardId } },
					{
						onSuccess: (started) => onStarted(started.run_id),
						onError: (error) => onError(fixCiMessage(error)),
					},
				)
			}
		>
			<Wrench aria-hidden="true" className="size-3.5" />
			Corriger la CI
		</Button>
	)
}
