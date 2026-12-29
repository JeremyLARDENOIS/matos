import { Link } from '@tanstack/react-router'
import {
	Brain,
	FileClock,
	FileText,
	History,
	LayoutGrid,
	type LucideIcon,
	Network,
	Plug,
	Radio,
	ShieldCheck,
	Sparkles,
	SquareTerminal,
} from 'lucide-react'
import {
	RAIL_FOCUS,
	RAIL_ICON,
	RAIL_ITEM,
} from '#/components/layout/rail-styles'
import { moveFocusBetweenLinks } from '#/components/layout/roving-focus'
import { AGENT_TABS, type AgentTabId } from '#/domain/agent-team/agent-tabs'
import { cn } from '#/lib/utils'

interface Props {
	agentId: string
	active: AgentTabId
}

const ICONS: Readonly<Record<AgentTabId, LucideIcon>> = {
	overview: LayoutGrid,
	instructions: FileText,
	memory: Brain,
	skills: Sparkles,
	sources: Radio,
	team: Network,
	connectors: Plug,
	runtime: SquareTerminal,
	perms: ShieldCheck,
	rev: FileClock,
}

const ITEM = cn(RAIL_ITEM, RAIL_FOCUS)

export function AgentSidebarView({ agentId, active }: Props) {
	return (
		<aside className="hidden w-56 shrink-0 flex-col overflow-x-hidden overflow-y-auto border-r border-rail-border bg-rail lg:flex">
			<nav
				aria-label="Sections de l'agent"
				className="flex flex-col gap-px px-2.5 py-3"
				onKeyDown={moveFocusBetweenLinks}
			>
				{AGENT_TABS.map((tab) => {
					const Icon = ICONS[tab.id]
					const current = {
						'aria-current': tab.id === active ? ('page' as const) : undefined,
					}
					return (
						<Link
							key={tab.id}
							to="/agents/$agentId/{-$tab}"
							resetScroll={false}
							params={{ agentId, tab: tab.id }}
							activeProps={current}
							inactiveProps={current}
							className={ITEM}
						>
							<Icon
								aria-hidden="true"
								strokeWidth={1.7}
								className={RAIL_ICON}
							/>
							{tab.label}
						</Link>
					)
				})}
				<Link
					to="/audit/{-$tab}"
					params={{ tab: 'runs' }}
					className={cn(ITEM, 'mt-4')}
				>
					<History aria-hidden="true" strokeWidth={1.7} className={RAIL_ICON} />
					Audit →
				</Link>
			</nav>
		</aside>
	)
}
