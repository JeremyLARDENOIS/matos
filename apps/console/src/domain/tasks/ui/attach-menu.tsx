import { Folder, Paperclip, Plus } from 'lucide-react'
import { useRef, useState } from 'react'
import { normalize } from '#/components/ui/combobox-model'
import {
	DropdownMenu,
	DropdownMenuContent,
	DropdownMenuItem,
	DropdownMenuRadioGroup,
	DropdownMenuRadioItem,
	DropdownMenuSub,
	DropdownMenuSubContent,
	DropdownMenuSubTrigger,
	DropdownMenuTrigger,
} from '#/components/ui/dropdown-menu'
import { ACCEPT, type FileKind } from '#/domain/tasks/attachments'
import type { RepositoryOffer } from '#/domain/tasks/repository-offer'
import { NoResult, Search } from '#/domain/tasks/ui/menu-search'
import { RepositorySubmenu } from '#/domain/tasks/ui/repository-submenu'

interface Choice {
	value: string
	label: string
}

interface Props {
	/** Sans projets, l'entrée n'apparaît pas. */
	projects?: ReadonlyArray<Choice>
	project?: string
	onProject?: (project: string) => void
	repositories: RepositoryOffer
	repos: ReadonlyArray<string>
	onRepos: (repos: string[]) => void
	onFiles?: (files: File[]) => void
	fileKind?: FileKind
}

const matches = (choice: Choice, query: string) =>
	normalize(choice.label).includes(normalize(query))

/** Le bouton « + » de la zone de saisie : les fichiers, le projet rattaché et les dépôts accessibles. */
export function AttachMenu({
	projects,
	project,
	onProject,
	repositories,
	repos,
	onRepos,
	onFiles,
	fileKind = 'any',
}: Props) {
	const picker = useRef<HTMLInputElement>(null)
	const [projectQuery, setProjectQuery] = useState('')
	const selectedProject = projects?.find(
		(choice) => choice.value === project,
	)?.label
	return (
		<>
			{onFiles ? (
				<input
					ref={picker}
					type="file"
					multiple
					hidden
					tabIndex={-1}
					aria-label="Choisir des fichiers"
					accept={ACCEPT[fileKind]}
					onChange={(event) => {
						const files = Array.from(event.target.files ?? [])
						event.target.value = ''
						if (files.length > 0) onFiles(files)
					}}
				/>
			) : null}
			<DropdownMenu>
				<DropdownMenuTrigger
					aria-label={
						projects
							? 'Ajouter un fichier, un projet ou des dépôts'
							: 'Ajouter un fichier ou des dépôts'
					}
					className="squircle grid size-[34px] cursor-pointer place-items-center rounded-md text-foreground/80 transition-colors hover:bg-tile hover:text-foreground focus-visible:outline-2 focus-visible:outline-ring data-[state=open]:bg-tile"
				>
					<Plus aria-hidden="true" className="size-[17px]" />
				</DropdownMenuTrigger>
				<DropdownMenuContent
					align="start"
					side="bottom"
					className="squircle w-[220px] rounded-xl p-1.5"
				>
					{onFiles ? (
						<DropdownMenuItem onSelect={() => picker.current?.click()}>
							<Paperclip aria-hidden="true" />
							{fileKind === 'readable'
								? 'PDF, audio ou vidéo'
								: 'Ajouter des fichiers'}
						</DropdownMenuItem>
					) : null}
					{projects ? (
						<DropdownMenuSub onOpenChange={() => setProjectQuery('')}>
							<DropdownMenuSubTrigger disabled={projects.length === 0}>
								<Folder aria-hidden="true" />
								<span className="flex-1">Projet</span>
								{selectedProject ? (
									<span className="max-w-20 truncate text-xs text-muted-foreground">
										{selectedProject}
									</span>
								) : null}
							</DropdownMenuSubTrigger>
							<DropdownMenuSubContent className="squircle w-[280px] rounded-xl p-0">
								<Search
									label="Rechercher un projet"
									value={projectQuery}
									onChange={setProjectQuery}
								/>
								<div className="max-h-60 overflow-auto p-1">
									<DropdownMenuRadioGroup
										value={project}
										onValueChange={onProject}
									>
										{projects
											.filter((choice) => matches(choice, projectQuery))
											.map((choice) => (
												<DropdownMenuRadioItem
													key={choice.value}
													value={choice.value}
												>
													{choice.label}
												</DropdownMenuRadioItem>
											))}
									</DropdownMenuRadioGroup>
									{projects.some((choice) =>
										matches(choice, projectQuery),
									) ? null : (
										<NoResult />
									)}
								</div>
							</DropdownMenuSubContent>
						</DropdownMenuSub>
					) : null}
					<RepositorySubmenu
						offer={repositories}
						repos={repos}
						onRepos={onRepos}
					/>
				</DropdownMenuContent>
			</DropdownMenu>
		</>
	)
}
