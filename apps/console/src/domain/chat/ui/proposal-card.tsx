import { Link } from '@tanstack/react-router'
import type { Schemas } from '#/api/api.client'
import { Badge } from '#/components/ui/badge'
import { Button } from '#/components/ui/button'
import type { ProposalView } from '#/domain/chat/chat-state'
import {
	useMoveProposedCard,
	useProposedCard,
} from '#/domain/chat/hooks/use-proposed-card'
import { taskPathId } from '#/domain/tasks/task-ids'
import { isApiRequestError } from '#/lib/api-error'

interface Props {
	proposal: ProposalView
}

const COLUMN_LABELS: Record<Schemas.ColumnDto, string> = {
	proposed: 'Proposée',
	todo: 'À faire',
	in_progress: 'En cours',
	done: 'Terminée',
	rejected: 'Rejetée',
}

const COLUMN_BADGES: Record<
	Schemas.ColumnDto,
	'attention' | 'neutral' | 'running' | 'success' | 'danger'
> = {
	proposed: 'attention',
	todo: 'neutral',
	in_progress: 'running',
	done: 'success',
	rejected: 'danger',
}

export function ProposalCard({ proposal }: Props) {
	const card = useProposedCard(proposal.cardId)
	const move = useMoveProposedCard()
	const current = card.data?.card

	function moveTo(to: Schemas.ColumnDto) {
		if (!current) return
		move.mutate({
			path: { card_id: current.id },
			body: { to, expected_version: current.version },
		})
	}

	return (
		<article className="flex flex-col gap-2 rounded-lg border bg-card px-3 py-2">
			<div className="flex flex-wrap items-center gap-2">
				<Link
					to="/tasks/$taskId"
					params={{ taskId: taskPathId(proposal.cardId) }}
					className="min-w-0 flex-1 truncate text-[13px] font-semibold text-foreground hover:underline"
				>
					{current?.title ?? proposal.title}
				</Link>
				{current ? (
					<Badge variant={COLUMN_BADGES[current.column]}>
						{COLUMN_LABELS[current.column]}
					</Badge>
				) : null}
			</div>
			{current?.column === 'proposed' ? (
				<div className="flex gap-1.5">
					<Button
						size="sm"
						disabled={move.isPending}
						onClick={() => moveTo('todo')}
					>
						Accepter
					</Button>
					<Button
						size="sm"
						variant="outline"
						disabled={move.isPending}
						onClick={() => moveTo('rejected')}
					>
						Rejeter
					</Button>
				</div>
			) : null}
			{move.isError ? (
				<p role="alert" className="m-0 text-xs text-signal-danger">
					{isApiRequestError(move.error) && move.error.status === 409
						? 'La carte a changé entre-temps : rechargez la conversation puis réessayez.'
						: 'Impossible de déplacer la carte.'}
				</p>
			) : null}
		</article>
	)
}
