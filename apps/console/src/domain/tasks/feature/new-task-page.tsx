import { PixelCrab } from '#/components/brand/pixel-crab'
import { TaskComposer } from '#/domain/tasks/feature/task-composer'

interface Props {
	/** L'agent à préselectionner, sinon l'agent par défaut de l'organisation. */
	agentId?: string
}

/** Une nouvelle tâche : on écrit sa demande comme dans un chat, l'agent la prend aussitôt. */
export function NewTaskPage({ agentId }: Props) {
	return (
		<div className="flex min-h-0 flex-1 flex-col">
			<div className="flex-1" />
			<section className="mx-auto w-full max-w-[720px] px-5 pb-8 sm:px-8">
				<TaskComposer
					agentId={agentId}
					autoFocus
					heading={(agent) => (
						<div className="mb-5 grid gap-4">
							{agent ? <PixelCrab hue={agent.hue} scale={2} /> : null}
							<h1 className="m-0 text-page-title">
								{agent
									? `Que veux-tu confier à ${agent.name} ?`
									: 'Que veux-tu confier à ton équipe ?'}
							</h1>
						</div>
					)}
				/>
			</section>
		</div>
	)
}
