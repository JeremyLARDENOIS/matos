import { InlineAlert } from '#/components/layout/inline-alert'
import { Page } from '#/components/layout/page'
import { PageHeader } from '#/components/layout/page-header'
import { TableSkeleton } from '#/components/layout/table-skeleton'
import { Button } from '#/components/ui/button'
import { useRunners } from '#/domain/runners/hooks/use-runners'
import { RunnersEmpty } from '#/domain/runners/ui/runners-empty'
import { RunnersTable } from '#/domain/runners/ui/runners-table'
import { useNow } from '#/hooks/use-now'

const MINUTE_MS = 60_000

function summary(items: ReadonlyArray<{ online: boolean }>): string {
	const online = items.filter((runner) => runner.online).length
	return `${online} en ligne sur ${items.length}`
}

export function RunnersPage() {
	const runners = useRunners()
	const now = useNow(true, MINUTE_MS)
	const items = runners.data?.items ?? []

	return (
		<Page>
			<PageHeader
				title="Runners"
				description={
					runners.data && items.length > 0
						? `Les machines qui exécutent Claude Code et Codex pour les agents · ${summary(items)}`
						: 'Les machines qui exécutent Claude Code et Codex pour les agents'
				}
			/>
			{runners.isError ? (
				<div className="grid gap-2">
					<InlineAlert tone="danger">
						Impossible de charger les runners.
					</InlineAlert>
					<div>
						<Button variant="outline" onClick={() => void runners.refetch()}>
							Réessayer
						</Button>
					</div>
				</div>
			) : runners.isPending ? (
				<TableSkeleton rows={2} columns={4} />
			) : items.length === 0 ? (
				<RunnersEmpty />
			) : (
				<div className="overflow-hidden rounded-lg border bg-card">
					<RunnersTable items={items} now={now} />
				</div>
			)}
		</Page>
	)
}
