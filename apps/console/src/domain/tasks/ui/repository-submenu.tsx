import { useNavigate } from '@tanstack/react-router'
import { GitBranch } from 'lucide-react'
import { useState } from 'react'
import { normalize } from '#/components/ui/combobox-model'
import {
	DropdownMenuCheckboxItem,
	DropdownMenuItem,
	DropdownMenuSection,
	DropdownMenuSub,
	DropdownMenuSubContent,
	DropdownMenuSubTrigger,
} from '#/components/ui/dropdown-menu'
import {
	MAX_REPOSITORIES,
	type RepositoryOffer,
	sameRepository,
} from '#/domain/tasks/repository-offer'
import { NoResult, Search } from '#/domain/tasks/ui/menu-search'
import { RepositoryAvatar } from '#/domain/tasks/ui/repository-label'

const NOTE = 'm-0 px-3.5 py-3 text-[13px] text-muted-foreground'

function Unavailable({ kind }: { kind: RepositoryOffer['kind'] }) {
	const navigate = useNavigate()
	if (kind === 'loading') {
		return <output className={`block ${NOTE}`}>Chargement des dépôts…</output>
	}
	if (kind === 'error') {
		return (
			<p
				role="alert"
				className="m-0 px-3.5 py-3 text-[13px] text-signal-danger"
			>
				Impossible de charger les dépôts GitHub.
			</p>
		)
	}
	if (kind === 'not_connected') {
		return (
			<div className="p-1">
				<p className="m-0 px-2 py-2 text-[13px] text-muted-foreground">
					GitHub n'est pas connecté à l'organisation.
				</p>
				<DropdownMenuItem
					onSelect={() =>
						void navigate({ to: '/settings/integrations/github' })
					}
				>
					Connecter GitHub
				</DropdownMenuItem>
			</div>
		)
	}
	return <p className={NOTE}>L'installation GitHub n'atteint aucun dépôt.</p>
}

interface Props {
	offer: RepositoryOffer
	repos: ReadonlyArray<string>
	onRepos: (repos: string[]) => void
}

/** Les dépôts donnés à l'agent : les siens d'abord, puis ceux que GitHub atteint. */
export function RepositorySubmenu({ offer, repos, onRepos }: Props) {
	const [query, setQuery] = useState('')
	const found = offer.groups
		.map((group) => ({
			...group,
			names: group.names.filter((name) =>
				normalize(name).includes(normalize(query)),
			),
		}))
		.filter((group) => group.names.length > 0)
	const chosen = (name: string) =>
		repos.some((repo) => sameRepository(repo, name))
	return (
		<DropdownMenuSub onOpenChange={() => setQuery('')}>
			<DropdownMenuSubTrigger>
				<GitBranch aria-hidden="true" />
				<span className="flex-1">Dépôts</span>
				{repos.length > 0 ? (
					<span className="text-xs text-muted-foreground">{repos.length}</span>
				) : null}
			</DropdownMenuSubTrigger>
			<DropdownMenuSubContent className="squircle w-[320px] rounded-xl p-0 max-sm:-translate-x-53">
				{offer.groups.length === 0 ? (
					<Unavailable kind={offer.kind} />
				) : (
					<>
						<Search
							label="Rechercher un dépôt"
							value={query}
							onChange={setQuery}
						/>
						<div className="max-h-72 overflow-auto p-1">
							{found.map((group) => (
								<DropdownMenuSection key={group.label} label={group.label}>
									{group.names.map((name) => {
										const checked = chosen(name)
										return (
											<DropdownMenuCheckboxItem
												key={name}
												checked={checked}
												disabled={!checked && repos.length >= MAX_REPOSITORIES}
												onSelect={(event) => event.preventDefault()}
												onCheckedChange={(next) =>
													onRepos(
														next
															? [...repos, name]
															: repos.filter(
																	(repo) => !sameRepository(repo, name),
																),
													)
												}
											>
												<RepositoryAvatar name={name} />
												<span
													title={name}
													className="truncate font-mono text-[13px]"
												>
													{name}
												</span>
											</DropdownMenuCheckboxItem>
										)
									})}
								</DropdownMenuSection>
							))}
							{found.length === 0 ? <NoResult /> : null}
						</div>
						<p className="m-0 border-t border-hairline px-3.5 py-2 text-xs text-muted-foreground">
							{offer.hint}
						</p>
					</>
				)}
			</DropdownMenuSubContent>
		</DropdownMenuSub>
	)
}
