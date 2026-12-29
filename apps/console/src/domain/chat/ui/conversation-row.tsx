import { Link } from '@tanstack/react-router'
import type { Schemas } from '#/api/api.client'
import { Button } from '#/components/ui/button'
import { useMoney } from '#/domain/organization/hooks/use-money'
import { formatCost, relativeTime } from '#/lib/format'

interface Props {
	conversation: Schemas.ConversationSummaryResponse
	busy: boolean
	onArchive: () => void
}

export function ConversationRow({ conversation, busy, onArchive }: Props) {
	const money = useMoney()
	return (
		<li className="flex items-center gap-3 rounded-lg border bg-card px-3 py-2.5">
			<div className="min-w-0 flex-1">
				<Link
					to="/chat/$conversationId"
					params={{ conversationId: conversation.id }}
					className="block truncate text-[13px] font-semibold text-foreground hover:underline"
				>
					{conversation.title}
				</Link>
				<p className="figures m-0 mt-0.5 text-xs text-muted-foreground">
					{relativeTime(conversation.updated_at)} ·{' '}
					{formatCost(conversation.cost_micros, money)}
				</p>
			</div>
			<Button
				variant="ghost"
				size="sm"
				disabled={busy}
				aria-label={`Archiver ${conversation.title}`}
				onClick={onArchive}
			>
				Archiver
			</Button>
		</li>
	)
}
