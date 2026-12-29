import { CirclePause } from 'lucide-react'
import type { ComponentProps } from 'react'
import type { Schemas } from '#/api/api.client'
import { Button } from '#/components/ui/button'
import type { AgentForm } from '#/domain/agent-team/agent-config'
import type { Harness } from '#/domain/agent-team/harness'
import type { AgentUsageView } from '#/domain/agent-team/hooks/use-agent-usage'
import type { TeamAgent } from '#/domain/agent-team/team-agent'
import { CurrentRun } from '#/domain/agent-team/ui/current-run'
import { IdentitySection } from '#/domain/agent-team/ui/identity-section'
import { RecentTasks } from '#/domain/agent-team/ui/recent-tasks'
import { RunOutcomes } from '#/domain/agent-team/ui/run-outcomes'
import {
	AccessCard,
	ConfigurationCard,
	TeamCard,
} from '#/domain/agent-team/ui/setup-cards'
import { UsageSection } from '#/domain/agent-team/ui/usage-section'
import type { ProviderList } from '#/domain/providers/hooks/use-provider-list'
import type { Task } from '#/domain/tasks/model'
import type { Money } from '#/lib/format'

interface Props {
	agent: TeamAgent
	form: AgentForm
	adapter: string
	harnesses: ReadonlyArray<Harness>
	providers: ProviderList
	parent: TeamAgent | undefined
	subs: ReadonlyArray<TeamAgent>
	tasks: ReadonlyArray<Task>
	taskCount: number
	tasksLoading: boolean
	tasksError: boolean
	activeRun: Schemas.ActiveRunResponse | undefined
	identity: ComponentProps<typeof IdentitySection>
	usage: AgentUsageView
	money: Money
	resuming: boolean
	onResume: () => void
}

export function OverviewTab({
	agent,
	form,
	adapter,
	harnesses,
	providers,
	parent,
	subs,
	tasks,
	taskCount,
	tasksLoading,
	tasksError,
	activeRun,
	identity,
	usage,
	money,
	resuming,
	onResume,
}: Props) {
	return (
		<>
			{agent.paused ? (
				<div className="flex flex-wrap items-center gap-3 rounded-lg border border-signal-attention/45 bg-signal-attention/12 px-3 py-1.5 text-signal-attention-ink">
					<CirclePause aria-hidden="true" className="size-4 shrink-0" />
					<span className="flex-1 font-medium">Cet agent est en pause</span>
					<Button
						type="button"
						variant="outline"
						size="sm"
						disabled={resuming}
						onClick={onResume}
					>
						Reprendre
					</Button>
				</div>
			) : null}

			{activeRun ? <CurrentRun run={activeRun} /> : null}

			<UsageSection agentId={agent.id} view={usage} money={money} />

			<div className="grid gap-x-4 gap-y-5 min-[700px]:grid-cols-2 min-[1100px]:grid-cols-3 [&>section>div]:flex-1 min-[700px]:[&>section:first-child]:col-span-2">
				<RecentTasks
					tasks={tasks}
					total={taskCount}
					loading={tasksLoading}
					error={tasksError}
					period={usage.period}
					times={usage.taskTimes}
				/>
				<RunOutcomes total={usage.usage.total} status={usage.status} />
				<ConfigurationCard
					agentId={agent.id}
					form={form}
					adapter={adapter}
					harnesses={harnesses}
					providers={providers}
				/>
				<TeamCard agent={agent} parent={parent} subs={subs} />
				<AccessCard agent={agent} />
			</div>

			<IdentitySection {...identity} />
		</>
	)
}
