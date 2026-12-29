import { Link } from '@tanstack/react-router'
import { PixelCrab } from '#/components/brand/pixel-crab'
import type { TeamAgent } from '#/domain/agent-team/team-agent'
import {
	type AgentActivity,
	type AgentState,
	accessSummary,
	agentState,
	runsLabel,
	STATE_LABELS,
	tileLayout,
} from '#/domain/agent-team/team-card'
import { ProviderGapBadge } from '#/domain/agent-team/ui/provider-gap-badge'
import { formatCost } from '#/domain/dashboard/format'
import { useMoney } from '#/domain/organization/hooks/use-money'
import { cn } from '#/lib/utils'

interface Props {
	agent: TeamAgent
	missingProvider: boolean
	activity: AgentActivity | 'loading' | 'unavailable'
}

const STATE_STYLE: Readonly<Record<AgentState, { dot: string; ink: string }>> =
	{
		working: { dot: 'bg-signal-running', ink: 'text-link' },
		available: { dot: 'bg-faint', ink: 'text-muted-foreground' },
		paused: { dot: 'bg-faint/50', ink: 'text-muted-foreground' },
		archived: { dot: 'bg-faint/50', ink: 'text-muted-foreground' },
	}

const CHIP = 'rounded-sm bg-tile px-2 py-[3px] text-[11.5px]'

export function AgentCard({ agent, missingProvider, activity }: Props) {
	const money = useMoney()
	const state = agentState(agent)
	const style = STATE_STYLE[state]
	const { tilt, rule } = tileLayout(agent.hue)
	const access = accessSummary(agent)
	const resting = state === 'paused' || state === 'archived'
	return (
		<article
			aria-labelledby={`agent-${agent.id}`}
			className="relative flex flex-col overflow-hidden rounded-xl bg-tile text-foreground squircle has-[a:focus-visible]:outline-2 has-[a:focus-visible]:outline-offset-2 has-[a:focus-visible]:outline-ring"
		>
			<div className="relative flex h-[168px] items-center justify-center">
				<span
					aria-hidden="true"
					className="absolute inset-x-0 top-1/2 h-px bg-border"
				/>
				<span
					aria-hidden="true"
					className="absolute inset-y-0 w-px bg-border"
					style={{ left: `${rule}%` }}
				/>
				<span
					aria-hidden="true"
					className="absolute top-6 right-7 size-1 rounded-full bg-foreground"
				/>
				<span
					aria-hidden="true"
					className={cn(
						'relative flex size-[104px] items-center justify-center rounded-sm bg-card shadow-raised',
						resting && 'opacity-55',
					)}
					style={{ transform: `rotate(${tilt}deg)` }}
				>
					<PixelCrab hue={agent.hue} scale={4} />
				</span>
				<span
					className={cn(
						'absolute top-3.5 left-3.5 inline-flex items-center gap-1.5 rounded-full bg-card px-2.5 py-1 text-xs',
						style.ink,
					)}
				>
					<span
						aria-hidden="true"
						className={cn('size-1.5 rounded-full', style.dot)}
					/>
					{STATE_LABELS[state]}
				</span>
			</div>
			<div className="flex flex-1 flex-col border-t bg-card px-[18px] pt-4 pb-[18px]">
				<div className="flex min-w-0 items-baseline gap-2">
					<h3 id={`agent-${agent.id}`} className="m-0 min-w-0 truncate">
						<Link
							to="/agents/$agentId/{-$tab}"
							resetScroll={false}
							params={{ agentId: agent.id }}
							className="text-base font-semibold text-foreground outline-none after:absolute after:inset-0 after:content-['']"
						>
							{agent.name}
						</Link>
					</h3>
					{agent.role ? (
						<span className="truncate text-[13px] text-muted-foreground">
							{agent.role}
						</span>
					) : null}
				</div>
				{agent.description ? (
					<p className="m-0 mt-1.5 line-clamp-3 text-[13px] leading-[1.45] text-foreground/80">
						{agent.description}
					</p>
				) : null}
				{missingProvider ? (
					<ProviderGapBadge agentId={agent.id} className="relative z-1 mt-3" />
				) : null}
				<ul
					aria-label="Profil"
					className="m-0 mt-3.5 mb-3.5 flex list-none flex-wrap gap-1.5 p-0"
				>
					{agent.generalist ? (
						<li className={cn(CHIP, 'font-medium text-foreground')}>
							Généraliste
						</li>
					) : null}
					{agent.model ? (
						<li className={cn(CHIP, 'font-mono')}>{agent.model}</li>
					) : null}
					{access ? (
						<li className={cn(CHIP, 'text-foreground/80')}>{access}</li>
					) : null}
				</ul>
				<p className="m-0 mt-auto flex justify-between gap-2 border-t border-hairline pt-3 text-[12.5px] text-muted-foreground">
					{activity === 'loading' ? (
						<span>Activité sur 14 j…</span>
					) : activity === 'unavailable' ? (
						<span>Activité sur 14 j indisponible</span>
					) : (
						<>
							<span>{runsLabel(activity.runs)}</span>
							<span className="font-medium text-foreground tabular-nums">
								{formatCost(activity.costMicros, money)}
							</span>
						</>
					)}
				</p>
			</div>
		</article>
	)
}
