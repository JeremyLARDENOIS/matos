import { Link } from '@tanstack/react-router'
import { Plus } from 'lucide-react'
import type { TeamAgent } from '#/domain/agent-team/team-agent'
import type { AgentActivity } from '#/domain/agent-team/team-card'
import { AgentCard } from '#/domain/agent-team/ui/agent-card'

interface Props {
	agents: ReadonlyArray<TeamAgent>
	activity: ReadonlyMap<string, AgentActivity> | 'loading' | 'unavailable'
	missing: (agent: TeamAgent) => boolean
}

const NONE: AgentActivity = { runs: 0, costMicros: 0 }

export function AgentGrid({ agents, activity, missing }: Props) {
	return (
		<div className="grid grid-cols-[repeat(auto-fill,minmax(min(300px,100%),1fr))] gap-4">
			{agents.map((agent) => (
				<AgentCard
					key={agent.id}
					agent={agent}
					missingProvider={missing(agent)}
					activity={
						typeof activity === 'string'
							? activity
							: (activity.get(agent.id) ?? NONE)
					}
				/>
			))}
			<RecruitCard />
		</div>
	)
}

function RecruitCard() {
	return (
		<Link
			to="/agents/nouveau"
			resetScroll={false}
			className="flex min-h-[380px] flex-col items-center justify-center gap-2.5 rounded-xl border-[1.5px] border-dashed border-border px-5 text-center text-sm font-medium text-foreground/80 squircle hover:bg-card focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring"
		>
			<span
				aria-hidden="true"
				className="flex size-11 items-center justify-center rounded-lg bg-tile"
			>
				<Plus className="size-5" />
			</span>
			Recruter un agent
			<span className="text-[13px] font-normal text-muted-foreground">
				Rôle, modèle, dépôts, permissions
			</span>
		</Link>
	)
}
