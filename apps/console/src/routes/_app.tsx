import {
	createFileRoute,
	Outlet,
	useLocation,
	useNavigate,
	useRouter,
} from '@tanstack/react-router'
import { useMemo } from 'react'
import { AuthGate } from '#/components/auth-gate'
import { AppRail, type RailBadges } from '#/components/layout/app-rail'
import { AppTopbar } from '#/components/layout/app-topbar'
import { breadcrumbs, type EntityNames } from '#/components/layout/breadcrumbs'
import { CommandPalette } from '#/components/layout/command-palette'
import { NAV_SECTIONS } from '#/components/layout/nav-items'
import type { PaletteCommand } from '#/components/layout/palette-filter'
import { useCommandPalette } from '#/components/layout/use-command-palette'
import { TooltipProvider } from '#/components/ui/tooltip'
import { useTeamAgents } from '#/domain/agent-team/hooks/use-team-agents'
import { usePendingApprovalsCount } from '#/domain/approvals/hooks/use-approvals'
import { useArtifact } from '#/domain/artifacts/hooks/use-artifacts'
import { useActiveRuns } from '#/domain/dashboard/hooks/use-dashboard-data'
import { UserMenuFeature } from '#/domain/identity/feature/account-features'
import { useMe } from '#/domain/identity/hooks/use-me'
import { useInboxUnreadCount } from '#/domain/inbox/hooks/use-inbox'
import { useRoutine } from '#/domain/routines/hooks/use-routines'
import { useSource } from '#/domain/sources/hooks/use-sources'
import { useCards } from '#/domain/tasks/hooks/use-tasks'
import { useMediaQuery } from '#/hooks/use-media-query'
import { usePersistedFlag } from '#/hooks/use-persisted-flag'
import { useRealtime } from '#/hooks/use-realtime'
import { useTheme } from '#/hooks/use-theme'
import { shortName } from '#/lib/agent-name'
import { resolveTheme, systemPrefersDark } from '#/lib/theme'
import { cn } from '#/lib/utils'

export const Route = createFileRoute('/_app')({ component: AppLayout })

const RAIL_STORAGE_KEY = 'matos.rail-expanded'

function entityIdOf(
	pathname: string,
	expected: 'sources' | 'routines' | 'artifacts',
): string | undefined {
	const [section, id] = pathname.split('/').filter(Boolean)
	if (section !== expected || !id || id === 'nouvelle') return undefined
	try {
		return decodeURIComponent(id)
	} catch {
		return id
	}
}

function AppLayout() {
	useRealtime()
	const [expanded, setExpanded] = usePersistedFlag(RAIL_STORAGE_KEY, true)
	const canExpand = useMediaQuery('(min-width: 1024px)')
	const { pathname } = useLocation()
	const navigate = useNavigate()
	const { open, setOpen } = useCommandPalette()
	const newTask = () => void navigate({ to: '/tasks/nouvelle' })
	const agents = useTeamAgents().data?.items
	const cards = useCards().data?.items
	const liveCount = useActiveRuns().data?.items.length ?? 0
	const organization = useMe().data?.organization.name
	const pendingApprovals = usePendingApprovalsCount()
	const unreadInbox = useInboxUnreadCount()
	const sourceId = entityIdOf(pathname, 'sources')
	const sourceName = useSource(sourceId ?? '', sourceId !== undefined).data
		?.name
	const routineId = entityIdOf(pathname, 'routines')
	const routineName = useRoutine(routineId ?? '', routineId !== undefined).data
		?.name
	const artifactId = entityIdOf(pathname, 'artifacts')
	const artifactTitle = useArtifact(artifactId ?? null).data?.title
	const badges = useMemo<RailBadges>(
		() => ({
			...(pendingApprovals > 0 ? { '/approvals': pendingApprovals } : {}),
			...(unreadInbox > 0 ? { '/inbox/{-$tab}': unreadInbox } : {}),
		}),
		[pendingApprovals, unreadInbox],
	)
	const router = useRouter()
	const liveAgents = useMemo(
		() =>
			(agents ?? [])
				.filter((a) => a.status === 'running')
				.map((a) => ({ id: a.id, name: shortName(a.name), hue: a.hue })),
		[agents],
	)
	const names = useMemo<EntityNames>(
		() => ({
			task: (id) => cards?.find((t) => t.id === id)?.title,
			agent: (id) => agents?.find((a) => a.id === id)?.name,
			source: (id) => (id === sourceId ? sourceName : undefined),
			routine: (id) => (id === routineId ? routineName : undefined),
			artifact: (id) => (id === artifactId ? artifactTitle : undefined),
		}),
		[
			cards,
			agents,
			sourceId,
			sourceName,
			routineId,
			routineName,
			artifactId,
			artifactTitle,
		],
	)
	const { preference, setPreference } = useTheme()
	const dark = resolveTheme(preference, systemPrefersDark()) === 'dark'

	const commands = useMemo<ReadonlyArray<PaletteCommand>>(
		() => [
			...NAV_SECTIONS.flatMap((section) =>
				section.items.map((item) => ({
					id: item.to,
					group: 'Aller à',
					label: item.label,
					icon: item.icon,
					to: item.to,
				})),
			),
			{
				id: 'new-task',
				group: 'Action',
				label: 'Nouvelle tâche',
				to: '/tasks/nouvelle',
			},
			{
				id: 'new-routine',
				group: 'Action',
				label: 'Nouvelle routine',
				to: '/routines/nouvelle',
			},
			{
				id: 'theme',
				group: 'Action',
				label: 'Changer de thème',
				run: () => setPreference(dark ? 'light' : 'dark'),
			},
		],
		[dark, setPreference],
	)

	function runCommand(command: PaletteCommand) {
		if (command.to) void navigate({ to: command.to })
		else command.run?.()
	}

	const fixedHeight = pathname.startsWith('/tasks/')

	return (
		<AuthGate>
			<TooltipProvider>
				<div
					className={cn(
						'flex',
						fixedHeight ? 'relative h-dvh overflow-hidden' : 'min-h-dvh',
					)}
				>
					<AppRail
						sections={NAV_SECTIONS}
						expanded={expanded}
						canExpand={canExpand}
						onExpandedChange={setExpanded}
						onSearch={() => setOpen(true)}
						onNewTask={newTask}
						liveAgents={liveAgents}
						liveCount={liveCount}
						badges={badges}
						organization={organization}
						footer={(isExpanded) => <UserMenuFeature compact={!isExpanded} />}
					/>
					<div className="flex min-h-0 min-w-0 flex-1 flex-col">
						<AppTopbar
							crumbs={breadcrumbs(pathname, names)}
							organization={organization}
							liveCount={liveCount}
							onSearch={() => setOpen(true)}
							dark={dark}
							onToggleTheme={() => setPreference(dark ? 'light' : 'dark')}
							onRefresh={() => void router.invalidate()}
							showRefresh={!pathname.startsWith('/tasks/')}
						/>
						<main className="flex min-h-0 min-w-0 flex-1 flex-col">
							<Outlet />
						</main>
					</div>
				</div>
				<CommandPalette
					open={open}
					onOpenChange={setOpen}
					commands={commands}
					onRun={runCommand}
				/>
			</TooltipProvider>
		</AuthGate>
	)
}
