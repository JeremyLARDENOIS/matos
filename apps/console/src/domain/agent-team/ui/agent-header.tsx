import {
	Archive,
	Download,
	MoreHorizontal,
	Pencil,
	Play,
	Star,
} from 'lucide-react'
import { useRef, useState } from 'react'
import { Button } from '#/components/ui/button'
import {
	DropdownMenu,
	DropdownMenuContent,
	DropdownMenuItem,
	DropdownMenuTrigger,
} from '#/components/ui/dropdown-menu'
import type { TeamAgent } from '#/domain/agent-team/team-agent'
import { AgentName } from '#/domain/agent-team/ui/agent-name'
import { Mascot, type MascotState } from '#/domain/agent-team/ui/mascot'
import { ProviderGapBadge } from '#/domain/agent-team/ui/provider-gap-badge'

interface Props {
	agent: TeamAgent
	title: string
	paused: boolean
	missingProvider?: boolean
	mood?: MascotState
	busy?: boolean
	/** Cet agent est celui des nouvelles tâches. */
	isDefault?: boolean
	onToggleDefault?: () => void
	onRename: (name: string) => void
	onResume: () => void
	onExport: () => void
	onToggleArchive: () => void
}

const BADGE =
	'inline-flex items-center gap-1 self-center rounded-full border px-2 py-px text-xs font-medium text-muted-foreground'
const ACTION = 'h-9 gap-2 px-3.5 text-[14px]'

export function AgentHeader({
	agent,
	title,
	paused,
	missingProvider = false,
	mood = 'idle',
	busy = false,
	isDefault = false,
	onToggleDefault,
	onRename,
	onResume,
	onExport,
	onToggleArchive,
}: Props) {
	const [renaming, setRenaming] = useState(false)
	const renameChosen = useRef(false)
	return (
		<header className="flex min-w-0 items-center gap-4">
			<Mascot
				name={agent.name}
				hue={agent.hue}
				state={mood}
				className="h-[60px] w-[71px] shrink-0"
			/>
			<div className="flex min-w-0 flex-col gap-1">
				<div className="flex min-w-0 flex-wrap items-baseline gap-x-2.5 gap-y-1">
					<AgentName
						name={agent.name}
						editing={renaming}
						disabled={busy}
						onEditingChange={setRenaming}
						onRename={onRename}
					/>
					{title ? (
						<span className="text-[14px] text-muted-foreground">{title}</span>
					) : null}
					{isDefault ? (
						<span className={BADGE}>
							<Star aria-hidden="true" className="size-3" />
							Agent par défaut
						</span>
					) : null}
					{agent.archived ? <span className={BADGE}>Archivé</span> : null}
				</div>
				{agent.description ? (
					<p className="m-0 max-w-[75ch]">{agent.description}</p>
				) : null}
				{missingProvider ? <ProviderGapBadge agentId={agent.id} /> : null}
			</div>
			<div className="ml-auto shrink-0 self-start">
				{agent.archived ? (
					<Button
						type="button"
						variant="outline"
						className={ACTION}
						disabled={busy}
						onClick={onToggleArchive}
					>
						Restaurer
					</Button>
				) : (
					<DropdownMenu>
						<DropdownMenuTrigger asChild>
							<Button
								type="button"
								variant="ghost"
								size="icon"
								className="size-9"
								aria-label="Plus d'actions"
								disabled={busy}
							>
								<MoreHorizontal aria-hidden="true" />
							</Button>
						</DropdownMenuTrigger>
						<DropdownMenuContent
							align="end"
							onCloseAutoFocus={(event) => {
								if (!renameChosen.current) return
								renameChosen.current = false
								event.preventDefault()
								setRenaming(true)
							}}
						>
							<DropdownMenuItem
								onSelect={() => {
									renameChosen.current = true
								}}
							>
								<Pencil aria-hidden="true" />
								Renommer
							</DropdownMenuItem>
							{paused ? (
								<DropdownMenuItem onSelect={onResume}>
									<Play aria-hidden="true" />
									Reprendre
								</DropdownMenuItem>
							) : null}
							{onToggleDefault ? (
								<DropdownMenuItem onSelect={onToggleDefault}>
									<Star aria-hidden="true" />
									{isDefault
										? 'Ne plus utiliser par défaut'
										: 'Utiliser par défaut pour les nouvelles tâches'}
								</DropdownMenuItem>
							) : null}
							<DropdownMenuItem onSelect={onExport}>
								<Download aria-hidden="true" />
								Exporter
							</DropdownMenuItem>
							<DropdownMenuItem
								variant="destructive"
								onSelect={onToggleArchive}
							>
								<Archive aria-hidden="true" />
								Archiver
							</DropdownMenuItem>
						</DropdownMenuContent>
					</DropdownMenu>
				)}
			</div>
		</header>
	)
}
