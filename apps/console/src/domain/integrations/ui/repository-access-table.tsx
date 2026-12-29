import { Link } from '@tanstack/react-router'
import type { Schemas } from '#/api/api.client'
import { PixelCrab } from '#/components/brand/pixel-crab'

export interface AccessAgent {
	id: string
	name: string
	hue: number
	repository_grants: ReadonlyArray<string>
}

interface Props {
	repositories: ReadonlyArray<Schemas.RepositoryResponse>
	agents: ReadonlyArray<AccessAgent>
	projectOf: (repository: string) => string | undefined
}

const same = (a: string, b: string) => a.toLowerCase() === b.toLowerCase()

export function hasGrant(agent: AccessAgent, repository: string): boolean {
	return agent.repository_grants.some((name) => same(name, repository))
}

const TH = 'border-b px-2 py-2.5 text-left text-[12.5px] font-medium'
const TD = 'border-b border-hairline px-2 py-2.5'

export function RepositoryAccessTable({
	repositories,
	agents,
	projectOf,
}: Props) {
	return (
		<div className="overflow-x-auto">
			<table className="w-full min-w-[560px] border-collapse text-[13.5px]">
				<thead className="text-muted-foreground">
					<tr>
						<th scope="col" className={`${TH} pl-0`}>
							Dépôt
						</th>
						<th scope="col" className={TH}>
							Projet
						</th>
						{agents.map((agent) => (
							<th key={agent.id} scope="col" className={TH}>
								<Link
									to="/agents/$agentId/{-$tab}"
									params={{ agentId: agent.id, tab: 'connectors' }}
									className="inline-flex items-center gap-1.5 whitespace-nowrap text-muted-foreground hover:text-foreground"
								>
									<PixelCrab hue={agent.hue} />
									{agent.name}
								</Link>
							</th>
						))}
					</tr>
				</thead>
				<tbody>
					{repositories.map((repository) => (
						<tr key={repository.full_name}>
							<th
								scope="row"
								className={`${TD} pl-0 text-left font-mono text-[12.5px] font-normal`}
							>
								<a
									href={repository.html_url}
									target="_blank"
									rel="noreferrer"
									className="text-foreground hover:text-link"
								>
									{repository.full_name}
								</a>
								{repository.private ? (
									<span className="ml-2 font-sans text-[11.5px] text-muted-foreground">
										privé
									</span>
								) : null}
							</th>
							<td className={`${TD} text-foreground/80`}>
								{projectOf(repository.full_name) ?? (
									<span className="text-muted-foreground">—</span>
								)}
							</td>
							{agents.map((agent) => (
								<td key={agent.id} className={TD}>
									{hasGrant(agent, repository.full_name) ? (
										<span className="squircle rounded-sm bg-tile px-2 py-[3px] text-[12px] font-medium text-foreground/80">
											Autorisé
										</span>
									) : (
										<span className="px-2 text-[12px] text-muted-foreground">
											Aucun
										</span>
									)}
								</td>
							))}
						</tr>
					))}
				</tbody>
			</table>
		</div>
	)
}
