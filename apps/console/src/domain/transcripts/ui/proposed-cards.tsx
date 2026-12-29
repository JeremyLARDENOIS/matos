import { Link } from '@tanstack/react-router'
import type { Schemas } from '#/api/api.client'
import { Button } from '#/components/ui/button'
import { taskPathId } from '#/domain/tasks/task-ids'

interface Props {
	cards: ReadonlyArray<Schemas.CardResponse>
	busy: boolean
	onMove: (card: Schemas.CardResponse, to: 'todo' | 'rejected') => void
}

export function ProposedCards({ cards, busy, onMove }: Props) {
	return (
		<ul className="m-0 grid list-none gap-2 p-0">
			{cards.map((card) => (
				<li
					key={card.id}
					className="flex min-w-0 flex-wrap items-center gap-2 rounded-lg border bg-card px-3 py-2"
				>
					<span className="min-w-0 flex-1">
						<Link
							to="/tasks/$taskId"
							params={{ taskId: taskPathId(card.id) }}
							className="text-[13px] font-semibold text-foreground hover:underline"
						>
							{card.title}
						</Link>
						{card.description ? (
							<p className="m-0 mt-1 line-clamp-2 text-xs text-muted-foreground">
								{card.description}
							</p>
						) : null}
					</span>
					<span className="flex gap-1">
						<Button
							size="sm"
							disabled={busy}
							aria-label={`Accepter ${card.title}`}
							onClick={() => onMove(card, 'todo')}
						>
							Accepter
						</Button>
						<Button
							size="sm"
							variant="outline"
							disabled={busy}
							aria-label={`Rejeter ${card.title}`}
							onClick={() => onMove(card, 'rejected')}
						>
							Rejeter
						</Button>
					</span>
				</li>
			))}
		</ul>
	)
}
