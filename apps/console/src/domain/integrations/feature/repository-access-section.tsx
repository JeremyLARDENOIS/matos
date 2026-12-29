import { Search } from 'lucide-react'
import { useState } from 'react'
import { InlineAlert } from '#/components/layout/inline-alert'
import { SectionTitle } from '#/components/layout/section-title'
import { Button } from '#/components/ui/button'
import { Input } from '#/components/ui/input'
import { useTeamAgents } from '#/domain/agent-team/hooks/use-team-agents'
import { useGithubRepositories } from '#/domain/integrations/hooks/use-github'
import { filterRepositories } from '#/domain/integrations/ui/repositories-list'
import { RepositoryAccessTable } from '#/domain/integrations/ui/repository-access-table'
import { useProjects } from '#/domain/projects/hooks/use-projects'

const Muted = ({ children }: { children: string }) => (
	<p className="m-0 text-[14px] text-muted-foreground">{children}</p>
)

export function RepositoryAccessSection() {
	const repositories = useGithubRepositories()
	const agents = useTeamAgents()
	const projects = useProjects(false).data?.items ?? []
	const [query, setQuery] = useState('')
	const all = repositories.data?.repositories ?? []
	const shown = filterRepositories(all, query)

	const projectOf = (repository: string) =>
		projects.find(
			({ project }) =>
				project.repository?.toLowerCase() === repository.toLowerCase(),
		)?.project.name

	return (
		<section aria-labelledby="github-repositories" className="mt-11">
			<SectionTitle
				id="github-repositories"
				title="Dépôts"
				description="Accès par agent."
				actions={
					repositories.data ? (
						<span className="text-[13px] text-muted-foreground tabular-nums">
							{all.length} dépôt{all.length > 1 ? 's' : ''} visible
							{all.length > 1 ? 's' : ''}
						</span>
					) : null
				}
			/>
			{repositories.isError || agents.isError ? (
				<div className="grid justify-items-start gap-2">
					<InlineAlert tone="danger" className="w-full">
						{repositories.isError
							? 'Impossible de charger les dépôts GitHub.'
							: 'Impossible de charger les agents.'}
					</InlineAlert>
					<Button
						variant="outline"
						onClick={() => {
							if (repositories.isError) void repositories.refetch()
							if (agents.isError) void agents.refetch()
						}}
					>
						Réessayer
					</Button>
				</div>
			) : repositories.isPending || agents.isPending ? (
				<output className="block text-[14px] text-muted-foreground">
					Chargement des dépôts…
				</output>
			) : all.length === 0 ? (
				<Muted>
					L'application GitHub n'a accès à aucun dépôt. Ajoutes-en depuis les
					réglages de l'installation sur GitHub.
				</Muted>
			) : (
				<div className="grid gap-3">
					{all.length > 8 ? (
						<Input
							type="search"
							aria-label="Rechercher un dépôt"
							placeholder="Rechercher un dépôt"
							value={query}
							onChange={(event) => setQuery(event.target.value)}
							leading={<Search aria-hidden="true" />}
							clearable
							wrapperClassName="max-w-[360px]"
						/>
					) : null}
					{shown.length === 0 ? (
						<Muted>{`Aucun dépôt ne correspond à « ${query.trim()} ».`}</Muted>
					) : (
						<RepositoryAccessTable
							repositories={shown}
							agents={agents.data.items.filter((agent) => !agent.archived)}
							projectOf={projectOf}
						/>
					)}
				</div>
			)}
		</section>
	)
}
