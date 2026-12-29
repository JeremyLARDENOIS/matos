import {
	Archive,
	BookOpenText,
	Plus,
	Search,
	SearchX,
	Sparkles,
} from 'lucide-react'
import { PixelCrab } from '#/components/brand/pixel-crab'
import { EmptyState } from '#/components/layout/empty-state'
import { Notice } from '#/components/layout/notice'
import { Page } from '#/components/layout/page'
import { PageHeader } from '#/components/layout/page-header'
import { SectionTitle } from '#/components/layout/section-title'
import { Button } from '#/components/ui/button'
import { Skeleton } from '#/components/ui/skeleton'
import { type Skill, sourceLabel } from '#/domain/skills/model'

export interface CrewMember {
	id: string
	name: string
	hue: number
}

interface Props {
	skills: ReadonlyArray<Skill>
	summary: string
	/** Agents qui chargent chaque compétence, par slug ; `null` tant que l'équipe n'est pas connue. */
	crews: ReadonlyMap<string, ReadonlyArray<CrewMember>> | null
	loading: boolean
	error: boolean
	query: string
	showArchived: boolean
	notice: string | null
	onQueryChange: (query: string) => void
	onToggleArchived: () => void
	onRetry: () => void
	onCreate: () => void
	onOpen: (skill: Skill) => void
}

const ACTION = 'h-9 rounded-md px-3.5 text-sm squircle'
const GRID =
	'grid grid-cols-[repeat(auto-fill,minmax(min(300px,100%),1fr))] gap-3.5'

export function SkillsView({
	skills,
	summary,
	crews,
	loading,
	error,
	query,
	showArchived,
	notice,
	onQueryChange,
	onToggleArchived,
	onRetry,
	onCreate,
	onOpen,
}: Props) {
	return (
		<Page>
			<PageHeader
				title="Compétences"
				description="Des savoir-faire écrits une fois, que tes agents chargent quand la tâche s'y prête."
				actions={
					<>
						<Button
							variant="secondary"
							className={ACTION}
							aria-pressed={showArchived}
							onClick={onToggleArchived}
						>
							{showArchived ? 'Voir les actives' : 'Voir les archivées'}
						</Button>
						<Button className={ACTION} onClick={onCreate}>
							<Plus aria-hidden="true" />
							Nouvelle compétence
						</Button>
					</>
				}
			/>
			<Notice message={notice} />
			<div className="flex flex-wrap items-center gap-2">
				<label className="flex min-h-9 flex-[0_1_320px] items-center gap-2 rounded-md border bg-card px-3 text-muted-foreground squircle focus-within:outline-2 focus-within:outline-offset-2 focus-within:outline-ring">
					<Search aria-hidden="true" className="size-[15px] shrink-0" />
					<input
						type="search"
						aria-label="Rechercher une compétence"
						placeholder="Nom, slug ou description"
						value={query}
						onChange={(event) => onQueryChange(event.target.value)}
						className="min-w-0 flex-1 bg-transparent text-[13px] text-foreground outline-none placeholder:text-muted-foreground"
					/>
				</label>
				{loading || error ? null : (
					<span className="ml-auto text-[13px] text-muted-foreground">
						{summary}
					</span>
				)}
			</div>
			<div className="mt-5">
				{error ? (
					<div role="alert" className="py-5">
						<SectionTitle
							title="Compétences indisponibles"
							description="Impossible de charger les compétences."
						/>
						<Button variant="outline" onClick={onRetry}>
							Réessayer
						</Button>
					</div>
				) : loading ? (
					<output className={GRID}>
						<span className="sr-only">Chargement des compétences…</span>
						{['a', 'b', 'c'].map((key) => (
							<Skeleton key={key} className="h-[188px] rounded-xl squircle" />
						))}
					</output>
				) : skills.length === 0 ? (
					query.trim() ? (
						<EmptyState
							icon={SearchX}
							title="Aucune compétence ne correspond"
							description="Essaie un autre nom, slug ou mot de la description."
							action={
								<Button variant="outline" onClick={() => onQueryChange('')}>
									Effacer la recherche
								</Button>
							}
						/>
					) : showArchived ? (
						<EmptyState
							icon={Archive}
							title="Aucune compétence archivée"
							description="Les compétences que tu archives apparaissent ici."
						/>
					) : (
						<EmptyState
							icon={Sparkles}
							title="Aucune compétence"
							description="Crée une compétence pour la donner à tes agents."
							action={
								<Button onClick={onCreate}>
									<Plus aria-hidden="true" />
									Créer une compétence
								</Button>
							}
						/>
					)
				) : (
					<ul className={`m-0 list-none p-0 ${GRID}`}>
						{skills.map((skill) => (
							<li key={skill.id}>
								<SkillCard
									skill={skill}
									crew={crews?.get(skill.slug) ?? null}
									onOpen={onOpen}
								/>
							</li>
						))}
					</ul>
				)}
			</div>
		</Page>
	)
}

interface CardProps {
	skill: Skill
	crew: ReadonlyArray<CrewMember> | null
	onOpen: (skill: Skill) => void
}

function SkillCard({ skill, crew, onOpen }: CardProps) {
	const users =
		crew === null
			? `${skill.used_by} ${skill.used_by > 1 ? 'agents' : 'agent'}`
			: crew.length > 0
				? crew.map((member) => member.name).join(', ')
				: 'Aucun agent'
	return (
		<button
			type="button"
			onClick={() => onOpen(skill)}
			aria-label={`Ouvrir ${skill.name}`}
			className="flex h-full w-full flex-col gap-3 rounded-xl border bg-card p-4 text-left text-foreground squircle hover:border-input/50 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring"
		>
			<span className="flex min-w-0 items-center gap-3">
				<span
					aria-hidden="true"
					className="flex size-10 shrink-0 items-center justify-center rounded-lg bg-tile squircle"
				>
					<BookOpenText className="size-[19px]" strokeWidth={1.7} />
				</span>
				<span className="min-w-0">
					<span className="block truncate text-[15px] font-semibold">
						{skill.name}
					</span>
					<span className="mt-0.5 block truncate font-mono text-xs text-muted-foreground">
						{skill.slug}
					</span>
				</span>
			</span>
			{skill.description ? (
				<span className="line-clamp-3 text-[13.5px] leading-normal text-foreground/80">
					{skill.description}
				</span>
			) : null}
			<span className="mt-auto flex min-w-0 items-center gap-2 border-t border-hairline pt-3 text-xs text-muted-foreground">
				{crew && crew.length > 0 ? (
					<span aria-hidden="true" className="flex shrink-0">
						{crew.slice(0, 3).map((member) => (
							<span
								key={member.id}
								className="-mr-[5px] flex size-6 items-center justify-center rounded-sm border-2 border-card bg-tile"
							>
								<PixelCrab hue={member.hue} />
							</span>
						))}
					</span>
				) : null}
				<span className="ml-2 min-w-0 truncate first:ml-0">{users}</span>
				<span className="ml-auto shrink-0 rounded-sm bg-tile px-2 py-0.5 text-foreground/80">
					{sourceLabel(skill.source)}
				</span>
			</span>
		</button>
	)
}
