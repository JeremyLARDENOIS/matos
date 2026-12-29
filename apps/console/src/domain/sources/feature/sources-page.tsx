import { Link } from '@tanstack/react-router'
import { Archive, Plus, Radio, Search, SearchX } from 'lucide-react'
import { type ReactNode, useMemo, useState } from 'react'
import { EmptyState } from '#/components/layout/empty-state'
import { InlineAlert } from '#/components/layout/inline-alert'
import { Notice, useNotice } from '#/components/layout/notice'
import { Page } from '#/components/layout/page'
import { PageHeader } from '#/components/layout/page-header'
import { SectionTitle } from '#/components/layout/section-title'
import { Button } from '#/components/ui/button'
import { Input } from '#/components/ui/input'
import { useTeamAgents } from '#/domain/agent-team/hooks/use-team-agents'
import { useProjects } from '#/domain/projects/hooks/use-projects'
import {
	useLatestSourceEvents,
	useSources,
	useUpdateSource,
} from '#/domain/sources/hooks/use-sources'
import {
	describeSourceError,
	filterSources,
	type Source,
} from '#/domain/sources/model'
import { LatestEvents } from '#/domain/sources/ui/latest-events'
import { SourceCard } from '#/domain/sources/ui/source-card'

function describe(sources: ReadonlyArray<Source>, archived: boolean): string {
	const total = sources.length
	const noun = total > 1 ? 'sources' : 'source'
	if (archived)
		return `${total} ${noun} ${total > 1 ? 'archivées' : 'archivée'}`
	const active = sources.filter((s) => s.enabled).length
	return `${total} ${noun} · ${active} ${active > 1 ? 'actives' : 'active'}`
}

function Muted({ children }: { children: ReactNode }) {
	return <p className="m-0 text-[14px] text-muted-foreground">{children}</p>
}

function Retry({ message, onRetry }: { message: string; onRetry: () => void }) {
	return (
		<div className="grid justify-items-start gap-2">
			<InlineAlert tone="danger" className="w-full">
				{message}
			</InlineAlert>
			<Button variant="outline" onClick={onRetry}>
				Réessayer
			</Button>
		</div>
	)
}

export function SourcesPage() {
	const [showArchived, setShowArchived] = useState(false)
	const [query, setQuery] = useState('')
	const [notice, notify] = useNotice()
	const sources = useSources(showArchived)
	const agents = useTeamAgents().data?.items ?? []
	const projects = useProjects(false).data?.items ?? []
	const update = useUpdateSource()
	const items = sources.data?.items ?? []
	const visible = useMemo(() => filterSources(items, query), [items, query])
	const latest = useLatestSourceEvents(items, !showArchived)

	const toggle = (source: Source, enabled: boolean) =>
		update.mutate(
			{ path: { source_id: source.id }, body: { enabled } },
			{
				onSuccess: () =>
					notify(
						`${enabled ? 'Source activée' : 'Source en pause'} : ${source.name}`,
					),
				onError: (error) => notify(describeSourceError(error)),
			},
		)

	const sourceName = (id: string) =>
		items.find((s) => s.id === id)?.name ?? 'Source inconnue'

	return (
		<Page>
			<PageHeader
				title="Sources"
				meta={
					sources.isPending || sources.isError ? undefined : (
						<span className="text-[13px] text-muted-foreground tabular-nums">
							{describe(items, showArchived)}
						</span>
					)
				}
				description="Les événements qui réveillent tes agents. Chaque source a un agent par défaut et un projet."
				actions={
					<>
						<Button
							variant="outline"
							size="lg"
							aria-pressed={showArchived}
							onClick={() => setShowArchived((value) => !value)}
						>
							{showArchived ? 'Voir les actives' : 'Voir les archivées'}
						</Button>
						<Button asChild size="lg">
							<Link to="/sources/nouvelle">
								<Plus aria-hidden="true" />
								Nouvelle source
							</Link>
						</Button>
					</>
				}
			/>
			<Notice message={notice} />
			<section aria-label="Sources configurées" className="grid gap-4">
				{items.length > 0 ? (
					<Input
						type="search"
						aria-label="Rechercher une source"
						placeholder="Rechercher…"
						value={query}
						onChange={(event) => setQuery(event.target.value)}
						leading={<Search aria-hidden="true" />}
						clearable
						wrapperClassName="max-w-[360px]"
					/>
				) : null}
				{sources.isError ? (
					<Retry
						message="Impossible de charger les sources."
						onRetry={() => void sources.refetch()}
					/>
				) : sources.isPending ? (
					<output className="block text-[14px] text-muted-foreground">
						Chargement des sources…
					</output>
				) : visible.length === 0 ? (
					query.trim() ? (
						<EmptyState
							icon={SearchX}
							title="Aucune source ne correspond"
							description="Essaie un autre mot."
							action={
								<Button variant="outline" onClick={() => setQuery('')}>
									Effacer la recherche
								</Button>
							}
						/>
					) : showArchived ? (
						<EmptyState
							icon={Archive}
							title="Aucune source archivée"
							description="Les sources que tu archives apparaissent ici."
						/>
					) : (
						<EmptyState
							icon={Radio}
							title="Aucune source"
							description="Crée un webhook pour transformer les événements de tes outils en tâches."
							action={
								<Button asChild>
									<Link to="/sources/nouvelle">
										<Plus aria-hidden="true" />
										Créer une source
									</Link>
								</Button>
							}
						/>
					)
				) : (
					<div className="grid grid-cols-[repeat(auto-fill,minmax(min(100%,320px),1fr))] gap-3.5">
						{visible.map((source) => {
							const agent = agents.find((a) => a.id === source.default_agent_id)
							const project = projects.find(
								({ project }) => project.id === source.project_id,
							)
							return (
								<SourceCard
									key={source.id}
									source={source}
									agent={agent}
									projectName={project?.project.name}
									busy={update.isPending}
									onToggle={toggle}
								/>
							)
						})}
					</div>
				)}
			</section>
			{showArchived || items.length === 0 ? null : (
				<section aria-labelledby="sources-events" className="mt-9">
					<SectionTitle
						id="sources-events"
						title="Derniers événements"
						description="Ce qui est arrivé, et ce qu'on en a fait."
					/>
					{latest.isError ? (
						<Retry
							message="Impossible de charger les derniers événements."
							onRetry={latest.refetch}
						/>
					) : latest.isPending ? (
						<output className="block text-[14px] text-muted-foreground">
							Chargement des événements…
						</output>
					) : latest.events.length === 0 ? (
						<Muted>Aucun événement reçu pour l'instant.</Muted>
					) : (
						<LatestEvents events={latest.events} sourceName={sourceName} />
					)}
				</section>
			)}
		</Page>
	)
}
