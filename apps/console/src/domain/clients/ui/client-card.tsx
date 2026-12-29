import { Link } from '@tanstack/react-router'
import type { Schemas } from '#/api/api.client'
import { Button } from '#/components/ui/button'
import { formatCount } from '#/lib/format'

interface Props {
	item: Schemas.ClientListItemResponse
	busy: boolean
	onEdit: () => void
	onToggleArchive: () => void
}

export function ClientCard({ item, busy, onEdit, onToggleArchive }: Props) {
	const { client, open_cards, project_count } = item
	return (
		<article className="flex min-w-0 flex-col gap-2 rounded-lg border bg-card px-3 py-2">
			<h3 className="m-0 text-[13px] font-semibold">
				<Link
					to="/clients/$clientId"
					params={{ clientId: client.id }}
					className="text-foreground hover:underline"
				>
					{client.name}
				</Link>
			</h3>
			{client.aliases.length > 0 ? (
				<p className="m-0 flex min-w-0 flex-wrap gap-x-2 font-mono text-[11.5px] text-faint">
					{client.aliases.map((alias) => (
						<span key={alias}>{alias}</span>
					))}
				</p>
			) : null}
			<div className="flex items-center justify-between gap-2">
				<span className="flex gap-1">
					<Button variant="outline" size="sm" onClick={onEdit} disabled={busy}>
						Modifier
					</Button>
					<Button
						variant="ghost"
						size="sm"
						onClick={onToggleArchive}
						disabled={busy}
					>
						{client.archived ? 'Restaurer' : 'Archiver'}
					</Button>
				</span>
				<span className="text-muted-foreground tabular-nums">
					{formatCount(project_count)}{' '}
					{project_count > 1 ? 'projets' : 'projet'}
					{' · '}
					{formatCount(open_cards)} {open_cards > 1 ? 'ouvertes' : 'ouverte'}
				</span>
			</div>
		</article>
	)
}
