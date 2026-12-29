import { Link } from '@tanstack/react-router'
import { Search, Sparkles } from 'lucide-react'
import { useState } from 'react'
import { Button } from '#/components/ui/button'
import { Checkbox } from '#/components/ui/checkbox'
import { Input } from '#/components/ui/input'
import { DetailSection } from '#/domain/agent-team/ui/panel'
import { Empty } from '#/domain/agent-team/ui/rows'
import { toggled } from '#/domain/agent-team/wizard'
import { filterSkills, type Skill } from '#/domain/skills/model'

interface Props {
	active: ReadonlyArray<string>
	selected: ReadonlyArray<string>
	catalog: ReadonlyArray<Skill>
	loading: boolean
	error: boolean
	busy: boolean
	onChange: (skills: ReadonlyArray<string>) => void
	onRetry: () => void
}

const ROW = 'border-t px-4 py-2.5 first:border-t-0'

export function SkillsTab({
	active,
	selected,
	catalog,
	loading,
	error,
	busy,
	onChange,
	onRetry,
}: Props) {
	const [query, setQuery] = useState('')
	const needle = query.trim()
	const unknown = active.filter(
		(slug) => !catalog.some((skill) => skill.slug === slug),
	)
	const shown = filterSkills(catalog, query)
	const shownUnknown = unknown.filter((slug) =>
		slug.toLowerCase().includes(needle.toLowerCase()),
	)
	return (
		<DetailSection
			title="Compétences"
			flush
			description={
				<>
					<b className="font-semibold text-foreground">
						{selected.length} {selected.length > 1 ? 'activées' : 'activée'}
					</b>{' '}
					· choisies parmi celles de l'organisation, appliquées au prochain run
				</>
			}
			actions={<Link to="/skills">Gérer les compétences</Link>}
		>
			{error ? (
				<div role="alert" className="grid justify-items-start gap-3 px-4 py-3">
					<p className="m-0 text-signal-danger">
						Impossible de charger les compétences.
					</p>
					<Button variant="outline" onClick={onRetry}>
						Réessayer
					</Button>
				</div>
			) : loading ? (
				<output className="block px-4 py-3 text-muted-foreground">
					Chargement des compétences…
				</output>
			) : (
				<>
					{catalog.length > 0 ? (
						<div className="border-b px-4 py-2.5">
							<Input
								type="search"
								aria-label="Rechercher une compétence"
								placeholder="Rechercher une compétence"
								value={query}
								onChange={(event) => setQuery(event.target.value)}
								leading={<Search aria-hidden="true" />}
								clearable
								wrapperClassName="max-w-[360px]"
							/>
						</div>
					) : null}
					{needle && shown.length + shownUnknown.length === 0 ? (
						<p role="status" className="m-0 px-4 py-3 text-muted-foreground">
							{`Aucune compétence ne correspond à « ${needle} ».`}
						</p>
					) : null}
					{shown.length + shownUnknown.length > 0 ? (
						<ul aria-label="Compétences" className="m-0 list-none p-0">
							{shown.map((skill) => (
								<li key={skill.slug} className={ROW}>
									<Checkbox
										label={skill.name}
										description={skill.description || skill.slug}
										checked={selected.includes(skill.slug)}
										disabled={busy}
										onCheckedChange={() =>
											onChange(toggled(selected, skill.slug))
										}
									/>
								</li>
							))}
							{shownUnknown.map((slug) => (
								<li key={slug} className={ROW}>
									<Checkbox
										label={slug}
										description="Absente de l'organisation"
										checked={selected.includes(slug)}
										disabled={busy}
										onCheckedChange={() => onChange(toggled(selected, slug))}
									/>
								</li>
							))}
						</ul>
					) : null}
					{catalog.length === 0 ? (
						<Empty
							icon={<Sparkles aria-hidden="true" className="mx-auto size-5" />}
							title="Aucune compétence dans l'organisation"
							className={unknown.length > 0 ? 'border-t' : undefined}
						>
							<p className="m-0 mb-3">
								Crée une compétence pour pouvoir la donner à cet agent.
							</p>
							<Button asChild variant="outline">
								<Link to="/skills">Créer une compétence</Link>
							</Button>
						</Empty>
					) : null}
				</>
			)}
		</DetailSection>
	)
}
