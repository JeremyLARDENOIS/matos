import { ChevronDown, Sparkles } from 'lucide-react'
import { useState } from 'react'
import { PixelCrab } from '#/components/brand/pixel-crab'
import { normalize } from '#/components/ui/combobox-model'
import {
	DropdownMenu,
	DropdownMenuContent,
	DropdownMenuItem,
	DropdownMenuRadioGroup,
	DropdownMenuRadioItem,
	DropdownMenuSection,
	DropdownMenuSeparator,
	DropdownMenuSub,
	DropdownMenuSubContent,
	DropdownMenuSubTrigger,
	DropdownMenuTrigger,
} from '#/components/ui/dropdown-menu'
import { AUTO } from '#/domain/tasks/routing'
import type { ModelGroup } from '#/domain/tasks/run-model'
import { NoResult, Search } from '#/domain/tasks/ui/menu-search'

export interface MenuAgent {
	id: string
	name: string
	hue: number
	description: string
	generalist: boolean
	model: string
}

interface Props {
	agents: ReadonlyArray<MenuAgent>
	value: string
	onChange: (agentId: string) => void
	/** Les modèles proposés avec le Généraliste ; absent, il est un agent comme les autres. */
	models?: ReadonlyArray<ModelGroup>
	/** Le modèle qui remplace celui du Généraliste ; null garde le sien. */
	runModel?: string | null
	onRunModel?: (model: string | null) => void
	/** Propose « Automatique » en tête : le Routeur choisit l'agent à l'envoi. */
	auto?: boolean
}

const AUTO_LABEL = 'Automatique'
const OWN_MODEL = 'auto'
const GENERALIST_HINT = 'Sans agent spécialisé'

function AutoIcon() {
	return (
		<span
			aria-hidden="true"
			className="grid size-5 shrink-0 place-items-center rounded-sm bg-tile text-muted-foreground"
		>
			<Sparkles className="size-3" />
		</span>
	)
}

/** Le choix de l'agent d'une tâche : un bouton avec son avatar et son nom, un menu avec recherche. */
export function AgentMenu({
	agents,
	value,
	onChange,
	models,
	runModel = null,
	onRunModel,
	auto = false,
}: Props) {
	const [query, setQuery] = useState('')
	const selected = agents.find((agent) => agent.id === value)
	const automatic = auto && value === AUTO
	const matches = (text: string) => normalize(text).includes(normalize(query))
	const generalist =
		models && onRunModel ? agents.find((agent) => agent.generalist) : undefined
	const showsGeneralist =
		generalist !== undefined && matches(`${generalist.name} ${GENERALIST_HINT}`)
	const showsAuto = auto && matches(`${AUTO_LABEL} routeur`)
	const shown = agents.filter(
		(agent) =>
			agent !== generalist && matches(`${agent.name} ${agent.description}`),
	)
	return (
		<DropdownMenu onOpenChange={() => setQuery('')}>
			<DropdownMenuTrigger
				aria-label={
					automatic
						? `Agent : ${AUTO_LABEL}`
						: selected
							? `Agent : ${selected.name}`
							: 'Choisir un agent'
				}
				className="squircle flex min-h-[30px] max-w-56 cursor-pointer items-center gap-1.5 rounded-md pr-2.5 pl-1.5 text-[13px] font-medium text-foreground outline-none transition-colors hover:bg-tile focus-visible:outline-2 focus-visible:outline-ring data-[state=open]:bg-tile"
			>
				{automatic ? (
					<AutoIcon />
				) : selected ? (
					<PixelCrab hue={selected.hue} />
				) : null}
				<span className="truncate">
					{automatic
						? AUTO_LABEL
						: selected
							? selected.name
							: 'Choisir un agent'}
				</span>
				<ChevronDown
					aria-hidden="true"
					className="size-3 shrink-0 text-muted-foreground"
				/>
			</DropdownMenuTrigger>
			<DropdownMenuContent
				align="start"
				side="bottom"
				className="squircle w-72 rounded-xl p-0"
			>
				<Search label="Rechercher un agent" value={query} onChange={setQuery} />
				<div className="max-h-64 overflow-auto p-1">
					<DropdownMenuRadioGroup value={value} onValueChange={onChange}>
						{showsAuto ? (
							<DropdownMenuRadioItem value={AUTO}>
								<AutoIcon />
								<span className="grid min-w-0">
									<span className="truncate text-[13px] font-medium">
										{AUTO_LABEL}
									</span>
									<span className="truncate text-xs text-muted-foreground">
										Matos confie la tâche à l'agent qui convient
									</span>
								</span>
							</DropdownMenuRadioItem>
						) : null}
						{shown.map((agent) => (
							<DropdownMenuRadioItem key={agent.id} value={agent.id}>
								<PixelCrab hue={agent.hue} />
								<span className="grid min-w-0">
									<span className="truncate text-[13px] font-medium">
										{agent.name}
									</span>
									{agent.description ? (
										<span className="truncate text-xs text-muted-foreground">
											{agent.description}
										</span>
									) : null}
								</span>
							</DropdownMenuRadioItem>
						))}
					</DropdownMenuRadioGroup>
					{shown.length === 0 && !showsAuto && !showsGeneralist ? (
						<NoResult />
					) : null}
				</div>
				{generalist && showsGeneralist ? (
					<>
						<DropdownMenuSeparator className="my-0" />
						<div className="p-1">
							<DropdownMenuSub>
								<DropdownMenuSubTrigger>
									<PixelCrab hue={generalist.hue} />
									<span className="grid min-w-0">
										<span className="truncate text-[13px] font-medium">
											{generalist.name}
										</span>
										<span className="truncate text-xs text-muted-foreground">
											{GENERALIST_HINT}
										</span>
									</span>
								</DropdownMenuSubTrigger>
								<DropdownMenuSubContent className="squircle max-h-80 w-60 overflow-auto rounded-xl max-sm:translate-x-43">
									<DropdownMenuRadioGroup
										value={
											value === generalist.id ? (runModel ?? OWN_MODEL) : ''
										}
										onValueChange={(model) =>
											onRunModel?.(model === OWN_MODEL ? null : model)
										}
									>
										<DropdownMenuRadioItem value={OWN_MODEL}>
											<span className="grid min-w-0">
												<span className="truncate text-[13px] font-medium">
													Auto
												</span>
												<span className="truncate text-xs text-muted-foreground">
													{generalist.model
														? `Son modèle : ${generalist.model}`
														: 'Le modèle par défaut'}
												</span>
											</span>
										</DropdownMenuRadioItem>
										{models?.map((group) => (
											<DropdownMenuSection
												key={group.harness}
												label={group.harness}
											>
												{group.models.map((model) => (
													<DropdownMenuRadioItem
														key={model}
														value={model}
														className="font-mono text-[12.5px]"
													>
														{model}
													</DropdownMenuRadioItem>
												))}
											</DropdownMenuSection>
										))}
									</DropdownMenuRadioGroup>
									{models?.length === 0 ? (
										<DropdownMenuItem disabled>
											Aucun fournisseur connecté
										</DropdownMenuItem>
									) : null}
								</DropdownMenuSubContent>
							</DropdownMenuSub>
						</div>
					</>
				) : null}
			</DropdownMenuContent>
		</DropdownMenu>
	)
}
