import { Link } from '@tanstack/react-router'
import { PixelCrab } from '#/components/brand/pixel-crab'
import { SectionTitle } from '#/components/layout/section-title'
import { formatCost, formatCount } from '#/domain/dashboard/format'
import type { AgentState, TeamMember } from '#/domain/dashboard/stats'
import {
	SectionState,
	type SectionStatus,
} from '#/domain/dashboard/ui/section-state'
import { useMoney } from '#/domain/organization/hooks/use-money'
import { cn } from '#/lib/utils'

const STATE: Readonly<
	Record<AgentState, { label: string; ink: string; dot: string }>
> = {
	working: { label: 'Au travail', ink: 'text-link', dot: 'bg-primary' },
	idle: { label: 'Disponible', ink: 'text-muted-foreground', dot: 'bg-faint' },
	paused: {
		label: 'En pause',
		ink: 'text-muted-foreground',
		dot: 'bg-signal-neutral',
	},
}

interface Props {
	status: SectionStatus
	members: ReadonlyArray<TeamMember>
	hidden: number
}

export function TeamGrid({ status, members, hidden }: Props) {
	const money = useMoney()
	return (
		<section aria-labelledby="team-h">
			<SectionTitle
				id="team-h"
				title="Équipe"
				description="Qui travaille, sur quoi, avec quel modèle."
				actions={
					hidden > 0 ? (
						<Link
							to="/agents"
							className="rounded-sm text-[13px] text-link hover:text-foreground focus-visible:outline-2 focus-visible:outline-ring"
						>
							{`${formatCount(hidden)} ${hidden > 1 ? 'autres agents' : 'autre agent'}`}
						</Link>
					) : null
				}
			/>
			{status === 'ready' && members.length > 0 ? (
				<ul className="m-0 mt-2 grid list-none grid-cols-[repeat(auto-fit,minmax(220px,1fr))] gap-3.5 p-0">
					{members.map((member) => {
						const state = STATE[member.state]
						return (
							<li key={member.id} className="min-w-0">
								<Link
									to="/agents/$agentId/{-$tab}"
									params={{ agentId: member.id }}
									className="flex h-full flex-col gap-3.5 rounded-xl bg-tile p-4 text-foreground squircle hover:bg-secondary focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring"
								>
									<span className="flex items-center justify-between">
										<span className="grid size-[52px] place-items-center rounded-lg bg-card shadow-[0_1px_0_var(--border)]">
											<PixelCrab hue={member.hue} scale={2} />
										</span>
										<span
											className={cn(
												'flex items-center gap-1.5 text-xs',
												state.ink,
											)}
										>
											<span
												aria-hidden="true"
												className={cn('size-1.5 rounded-full', state.dot)}
											/>
											{state.label}
										</span>
									</span>
									<span className="min-w-0">
										<span className="block truncate text-[15px] font-semibold">
											{member.name}
										</span>
										<span className="mt-0.5 block truncate text-[13px] text-muted-foreground">
											{member.doing}
										</span>
									</span>
									<span className="mt-auto flex justify-between gap-3 border-t pt-3 text-xs text-muted-foreground">
										<span className="min-w-0 truncate font-mono">
											{member.model}
										</span>
										{member.costMicros === undefined ? null : (
											<span className="figures whitespace-nowrap">
												{formatCost(member.costMicros, money)}
											</span>
										)}
									</span>
								</Link>
							</li>
						)
					})}
				</ul>
			) : (
				<SectionState
					status={status}
					empty="Aucun agent dans l'équipe pour le moment."
					error="Impossible de charger l'équipe."
				/>
			)}
		</section>
	)
}
