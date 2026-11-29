import { ChevronDown } from 'lucide-react'
import { useState } from 'react'
import { normalize } from '#/components/ui/combobox-model'
import {
	DropdownMenu,
	DropdownMenuContent,
	DropdownMenuRadioGroup,
	DropdownMenuRadioItem,
	DropdownMenuTrigger,
} from '#/components/ui/dropdown-menu'
import { AgentAvatar } from '#/domain/tasks/ui/agent-chip'
import { NoResult, Search } from '#/domain/tasks/ui/attach-menu'

export interface MenuAgent {
	id: string
	name: string
	hue: number
	description: string
}

interface Props {
	agents: ReadonlyArray<MenuAgent>
	value: string
	onChange: (agentId: string) => void
}

/** Le choix de l'agent d'une tâche : un bouton avec son avatar et son nom, un menu avec recherche. */
export function AgentMenu({ agents, value, onChange }: Props) {
	const [query, setQuery] = useState('')
	const selected = agents.find((agent) => agent.id === value)
	const shown = agents.filter((agent) =>
		normalize(`${agent.name} ${agent.description}`).includes(normalize(query)),
	)
	return (
		<DropdownMenu onOpenChange={() => setQuery('')}>
			<DropdownMenuTrigger
				aria-label="Agent"
				className="flex h-8 max-w-56 cursor-pointer items-center gap-2 rounded-full border bg-background px-3 text-[13px] text-foreground outline-none hover:bg-foreground/5 focus-visible:border-primary"
			>
				{selected ? <AgentAvatar hue={selected.hue} size={20} /> : null}
				<span className="truncate">
					{selected ? selected.name : 'Choisir un agent'}
				</span>
				<ChevronDown
					aria-hidden="true"
					className="size-4 shrink-0 text-muted-foreground"
				/>
			</DropdownMenuTrigger>
			<DropdownMenuContent align="end" side="bottom" className="w-72 p-0">
				<Search label="Rechercher un agent" value={query} onChange={setQuery} />
				<div className="max-h-64 overflow-auto p-1">
					<DropdownMenuRadioGroup value={value} onValueChange={onChange}>
						{shown.map((agent) => (
							<DropdownMenuRadioItem key={agent.id} value={agent.id}>
								<AgentAvatar hue={agent.hue} size={22} />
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
					{shown.length === 0 ? <NoResult /> : null}
				</div>
			</DropdownMenuContent>
		</DropdownMenu>
	)
}
