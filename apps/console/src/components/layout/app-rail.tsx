import { Link, useLocation } from '@tanstack/react-router'
import type { LucideIcon } from 'lucide-react'
import { Menu, PanelLeft, Plus, Search } from 'lucide-react'
import { type ReactNode, useState } from 'react'
import { MatosMark } from '#/components/brand/matos-mark'
import { PixelCrab } from '#/components/brand/pixel-crab'
import {
	ATTENTION_DESTINATIONS,
	type NavItem,
	type NavSection,
} from '#/components/layout/nav-items'
import {
	RAIL_FOCUS,
	RAIL_ICON,
	RAIL_ITEM,
} from '#/components/layout/rail-styles'
import { moveFocusBetweenLinks } from '#/components/layout/roving-focus'
import {
	Sheet,
	SheetContent,
	SheetDescription,
	SheetTitle,
} from '#/components/ui/sheet'
import {
	Tooltip,
	TooltipContent,
	TooltipTrigger,
} from '#/components/ui/tooltip'
import { cn } from '#/lib/utils'

export type RailBadges = Readonly<Partial<Record<NavItem['to'], number>>>

export interface RailAgent {
	id: string
	name: string
	hue: number
}

interface Props {
	sections: ReadonlyArray<NavSection>
	expanded: boolean
	canExpand: boolean
	mobile?: boolean
	onExpandedChange: (expanded: boolean) => void
	footer?: (expanded: boolean) => ReactNode
	badges?: RailBadges
	onSearch?: () => void
	onNewTask?: () => void
	organization?: string
	liveCount?: number
	liveAgents?: ReadonlyArray<RailAgent>
}

const ICON_BUTTON = cn(
	'grid size-8 shrink-0 place-items-center rounded-lg text-rail-foreground transition-colors duration-150 hover:bg-rail-accent/60',
	RAIL_FOCUS,
)

const VISIBLE_CREW = 3

function Dot({ attention }: { attention: boolean }) {
	return (
		<span
			aria-hidden="true"
			className={cn(
				'absolute top-1.5 right-2 size-1.5 rounded-full',
				attention ? 'bg-signal-attention' : 'bg-primary',
			)}
		/>
	)
}

function WithTooltip({
	expanded,
	label,
	children,
}: {
	expanded: boolean
	label: string
	children: ReactNode
}) {
	if (expanded) return children
	return (
		<Tooltip>
			<TooltipTrigger asChild>{children}</TooltipTrigger>
			<TooltipContent side="right">{label}</TooltipContent>
		</Tooltip>
	)
}

function ItemIcon({ icon: Icon }: { icon: LucideIcon }) {
	return <Icon aria-hidden="true" strokeWidth={1.7} className={RAIL_ICON} />
}

function RailLink({
	item,
	expanded,
	count,
	liveCount,
}: {
	item: NavItem
	expanded: boolean
	count: number | undefined
	liveCount: number
}) {
	const attention = ATTENTION_DESTINATIONS.has(item.to)
	const live = item.live === true && liveCount > 0
	const shown = count !== undefined && count >= 100 ? '100+' : count
	return (
		<WithTooltip expanded={expanded} label={item.label}>
			<Link
				to={item.to}
				activeOptions={{ exact: item.to === '/' }}
				aria-label={expanded ? undefined : item.label}
				className={cn(
					RAIL_ITEM,
					!expanded && 'justify-center px-0',
					RAIL_FOCUS,
				)}
			>
				<ItemIcon icon={item.icon} />
				{expanded ? (
					<>
						<span className="min-w-0 flex-1 truncate">{item.label}</span>
						{shown !== undefined ? (
							<span
								className={cn(
									'figures text-xs font-semibold',
									attention
										? 'text-signal-attention-ink'
										: 'text-rail-foreground',
								)}
							>
								{shown}
							</span>
						) : null}
					</>
				) : live || (count !== undefined && count > 0) ? (
					<Dot attention={attention && count !== undefined && count > 0} />
				) : null}
			</Link>
		</WithTooltip>
	)
}

function CrewCard({ agents }: { agents: ReadonlyArray<RailAgent> }) {
	const count = agents.length
	const title =
		count === 0
			? 'Aucun agent actif'
			: count === 1
				? '1 agent actif'
				: `${count} agents actifs`
	return (
		<Link
			to="/agents"
			className={cn(
				'squircle mx-3 mb-2.5 block rounded-xl border bg-card px-3.5 py-3 text-foreground transition-colors duration-150 hover:border-input/60',
				RAIL_FOCUS,
			)}
		>
			<span className="flex items-center">
				{agents.slice(0, VISIBLE_CREW).map((agent) => (
					<span
						key={agent.id}
						className="squircle -mr-1.5 grid size-7 place-items-center rounded-lg border-2 border-card bg-tile"
					>
						<PixelCrab hue={agent.hue} />
					</span>
				))}
				<span
					className={cn(
						'text-[13px] font-semibold whitespace-nowrap',
						count > 0 && 'ml-3.5',
					)}
				>
					{title}
				</span>
			</span>
			<span className="mt-1.5 block truncate text-xs text-muted-foreground">
				{count > 0
					? agents.map((agent) => agent.name).join(', ')
					: "Voir l'équipe"}
			</span>
		</Link>
	)
}

export function AppRail({
	sections,
	expanded,
	canExpand,
	mobile = false,
	onExpandedChange,
	footer,
	badges,
	onSearch,
	onNewTask,
	organization,
	liveCount = 0,
	liveAgents,
}: Props) {
	const { pathname } = useLocation()
	const [menuPath, setMenuPath] = useState<string | null>(null)
	const menuOpen = menuPath === pathname
	const isExpanded = mobile || (expanded && canExpand)
	const toggleLabel = isExpanded
		? 'Réduire la navigation'
		: 'Déplier la navigation'

	const body = (
		<>
			<div className="flex flex-1 flex-col px-2.5 pt-1 pb-3">
				{onNewTask ? (
					<WithTooltip expanded={isExpanded} label="Nouvelle tâche">
						<button
							type="button"
							onClick={onNewTask}
							aria-label={isExpanded ? undefined : 'Nouvelle tâche'}
							className={cn(
								RAIL_ITEM,
								!isExpanded && 'justify-center px-0',
								RAIL_FOCUS,
							)}
						>
							<ItemIcon icon={Plus} />
							{isExpanded ? (
								<span className="flex-1 truncate">Nouvelle tâche</span>
							) : null}
						</button>
					</WithTooltip>
				) : null}
				<nav
					aria-label="Navigation principale"
					className="flex flex-col"
					onKeyDown={moveFocusBetweenLinks}
				>
					{sections.map((section, index) => {
						const labelId = `rail-section-${index}`
						return (
							<div
								key={section.label || 'general'}
								className={cn(
									'flex flex-col gap-px',
									index > 0 && (isExpanded ? 'mt-4' : 'mt-3.5'),
								)}
							>
								{section.label ? (
									<p
										id={labelId}
										className={cn(
											'px-2.5 pb-1.5 text-xs text-muted-foreground',
											!isExpanded && 'sr-only',
										)}
									>
										{section.label}
									</p>
								) : null}
								<ul
									aria-labelledby={section.label ? labelId : undefined}
									aria-label={section.label ? undefined : 'Général'}
									className="flex flex-col gap-px"
								>
									{section.items.map((item) => (
										<li key={item.to}>
											<RailLink
												item={item}
												expanded={isExpanded}
												count={badges?.[item.to]}
												liveCount={liveCount}
											/>
										</li>
									))}
								</ul>
							</div>
						)
					})}
				</nav>
			</div>

			{isExpanded ? <CrewCard agents={liveAgents ?? []} /> : null}

			<div
				className={cn(
					'flex items-center gap-2.5 border-t border-rail-border pt-3 pb-3.5',
					isExpanded ? 'px-3.5' : 'justify-center px-0',
				)}
			>
				{footer ? footer(isExpanded) : null}
			</div>
		</>
	)

	if (mobile) {
		return (
			<>
				<header
					data-mobile-bar="true"
					className="sticky top-0 z-30 flex h-12 shrink-0 items-center gap-2 border-b border-rail-border bg-rail px-3"
				>
					<button
						type="button"
						onClick={() => setMenuPath(pathname)}
						aria-label="Ouvrir la navigation"
						aria-expanded={menuOpen}
						className={ICON_BUTTON}
					>
						<Menu
							aria-hidden="true"
							strokeWidth={1.8}
							className="size-[18px]"
						/>
					</button>
					<span
						aria-hidden="true"
						className="squircle grid size-[26px] shrink-0 place-items-center rounded-sm bg-action text-action-foreground"
					>
						<MatosMark className="size-4" />
					</span>
					{organization ? (
						<b className="min-w-0 flex-1 truncate text-[14px] font-semibold">
							{organization}
						</b>
					) : (
						<span className="flex-1" />
					)}
					{onSearch ? (
						<button
							type="button"
							onClick={onSearch}
							aria-label="Rechercher"
							className={ICON_BUTTON}
						>
							<Search
								aria-hidden="true"
								strokeWidth={1.8}
								className="size-[17px]"
							/>
						</button>
					) : null}
				</header>
				<Sheet
					open={menuOpen}
					onOpenChange={(open) => setMenuPath(open ? pathname : null)}
				>
					<SheetContent className="right-auto left-0 bg-rail text-foreground data-[state=closed]:slide-out-to-left data-[state=open]:slide-in-from-left sm:max-w-[320px] sm:border-r sm:border-l-0">
						<SheetTitle className="sr-only">Navigation</SheetTitle>
						<SheetDescription className="sr-only">
							Destinations de la console
						</SheetDescription>
						<div className="flex min-h-0 flex-1 flex-col overflow-y-auto pt-10">
							{body}
						</div>
					</SheetContent>
				</Sheet>
			</>
		)
	}

	return (
		<aside
			data-expanded={isExpanded}
			className={cn(
				'sticky top-0 flex h-dvh shrink-0 flex-col overflow-x-hidden overflow-y-auto border-r border-rail-border bg-rail transition-[width] duration-200 ease-out-expo',
				isExpanded ? 'w-64' : 'w-16',
			)}
		>
			<div
				className={cn(
					'flex gap-1 pt-3.5 pb-2.5',
					isExpanded ? 'items-center pr-2 pl-2.5' : 'flex-col items-center',
				)}
			>
				<div
					title={organization}
					className={cn(
						'flex min-h-9 min-w-0 items-center gap-2 px-1',
						isExpanded && 'flex-1',
					)}
				>
					<span
						aria-hidden="true"
						className="squircle grid size-[26px] shrink-0 place-items-center rounded-sm bg-action text-action-foreground"
					>
						<MatosMark className="size-4" />
					</span>
					{organization ? (
						<b
							className={cn(
								'truncate text-[14px] font-semibold',
								!isExpanded && 'sr-only',
							)}
						>
							{organization}
						</b>
					) : null}
				</div>
				{onSearch && isExpanded ? (
					<button
						type="button"
						onClick={onSearch}
						aria-label="Rechercher (⌘K)"
						title="Rechercher (⌘K)"
						className={ICON_BUTTON}
					>
						<Search
							aria-hidden="true"
							strokeWidth={1.8}
							className="size-[17px]"
						/>
					</button>
				) : null}
				{canExpand ? (
					<button
						type="button"
						onClick={() => onExpandedChange(!isExpanded)}
						aria-label={toggleLabel}
						aria-expanded={isExpanded}
						title={toggleLabel}
						className={ICON_BUTTON}
					>
						<PanelLeft
							aria-hidden="true"
							strokeWidth={1.8}
							className="size-[17px]"
						/>
					</button>
				) : null}
			</div>

			{body}
		</aside>
	)
}
