import { Link } from '@tanstack/react-router'
import { PixelCrab } from '#/components/brand/pixel-crab'
import { Button } from '#/components/ui/button'
import type { Task, TaskStatus } from '#/domain/tasks/model'
import { taskPathId } from '#/domain/tasks/task-ids'
import type { TaskGroup } from '#/domain/tasks/task-list'
import { StatusIcon } from '#/domain/tasks/ui/status-icon'
import { cn } from '#/lib/utils'

export interface AgentView {
	name: string
	fullName: string
	hue: number
	model: string
}

export type Decision = 'accept' | 'reject'

/** Au-delà, une section n'affiche que ses premières lignes et un bouton « N autres ». */
export const GROUP_PREVIEW = 5

const DOT: Record<TaskStatus, string> = {
	backlog: 'bg-signal-attention',
	progress: 'bg-primary',
	todo: 'bg-faint',
	done: 'bg-signal-success',
	cancelled: 'bg-faint',
}

const HINT: Partial<Record<TaskStatus, string>> = {
	backlog: 'Proposées par les agents, rien ne bouge sans toi.',
}

const ROW_BUTTON = 'squircle h-8 rounded-sm px-3'

const shortAge = (age: string) => age.replace('il y a ', '')

function GroupHeading({
	group,
	withHint = false,
	className,
}: {
	group: TaskGroup
	withHint?: boolean
	className?: string
}) {
	const hint = withHint && group.status ? HINT[group.status] : undefined
	return (
		<h2
			className={cn(
				'm-0 flex flex-wrap items-baseline gap-x-2 font-semibold',
				className,
			)}
		>
			{group.status ? (
				<span
					aria-hidden="true"
					className={cn(
						'size-2 shrink-0 self-center rounded-full',
						DOT[group.status],
					)}
				/>
			) : null}
			{group.label}
			<span className="font-normal text-muted-foreground tabular-nums">
				{group.tasks.length}
			</span>
			{hint ? (
				<span className="ml-1 text-[13px] font-normal text-muted-foreground">
					{hint}
				</span>
			) : null}
		</h2>
	)
}

function AgentLabel({
	task,
	agent,
	className,
}: {
	task: Task
	agent: AgentView
	className?: string
}) {
	return (
		<span className={cn('flex min-w-0 items-center gap-1.5', className)}>
			{task.agentId ? <PixelCrab hue={agent.hue} /> : null}
			<span
				className={cn('truncate', !task.agentId && 'text-muted-foreground')}
			>
				{agent.name}
			</span>
		</span>
	)
}

function TaskAge({ task, running }: { task: Task; running: boolean }) {
	if (!running) return shortAge(task.age)
	return (
		<>
			<StatusIcon status="progress" className="inline-block" />
			<span className="sr-only">Agent en cours</span>
		</>
	)
}

interface RowProps {
	task: Task
	agent: AgentView
	running: boolean
	showStatus: boolean
	decide: boolean
	deciding: boolean
	onDecide: (task: Task, decision: Decision) => void
}

function TaskRow({
	task,
	agent,
	running,
	showStatus,
	decide,
	deciding,
	onDecide,
}: RowProps) {
	return (
		<li className="relative flex flex-wrap items-center gap-x-3 gap-y-2 border-b px-1 py-2.5 hover:bg-tile/60">
			{showStatus ? (
				<StatusIcon status={running ? 'progress' : task.status} />
			) : null}
			<span className="w-16 shrink-0 font-mono text-xs text-muted-foreground">
				{task.shortId}
			</span>
			<Link
				to="/tasks/$taskId"
				params={{ taskId: taskPathId(task.id) }}
				className="min-w-0 flex-[1_1_360px] text-foreground outline-none after:absolute after:inset-0 after:rounded-sm focus-visible:after:outline-2 focus-visible:after:outline-ring"
			>
				<span className="block truncate text-[14.5px] font-medium">
					{task.title}
				</span>
				{task.note ? (
					<span className="mt-0.5 block truncate text-[13px] text-muted-foreground">
						{task.note}
					</span>
				) : null}
			</Link>
			<AgentLabel task={task} agent={agent} className="w-[116px] text-[13px]" />
			<span className="w-[52px] text-right text-xs whitespace-nowrap text-muted-foreground">
				<TaskAge task={task} running={running && !showStatus} />
			</span>
			{decide ? (
				<span className="relative z-10 flex gap-1.5">
					<Button
						className={ROW_BUTTON}
						disabled={deciding}
						aria-label={`Valider : ${task.title}`}
						onClick={() => onDecide(task, 'accept')}
					>
						Valider
					</Button>
					<Button
						variant="secondary"
						className={ROW_BUTTON}
						disabled={deciding}
						aria-label={`Rejeter : ${task.title}`}
						onClick={() => onDecide(task, 'reject')}
					>
						Rejeter
					</Button>
				</span>
			) : null}
		</li>
	)
}

interface ListProps {
	groups: TaskGroup[]
	agentOf: (agentId: string | null) => AgentView
	running: ReadonlySet<string>
	/** Les sections dépliées au-delà de leurs premières lignes. */
	expanded: ReadonlySet<string>
	onExpand: (key: string) => void
	/** La tâche dont la décision part au serveur. */
	deciding: string | null
	onDecide: (task: Task, decision: Decision) => void
}

export function TasksList({
	groups,
	agentOf,
	running,
	expanded,
	onExpand,
	deciding,
	onDecide,
}: ListProps) {
	return (
		<div className="mt-6 flex flex-col gap-7">
			{groups.map((group) => {
				const rows = expanded.has(group.key)
					? group.tasks
					: group.tasks.slice(0, GROUP_PREVIEW)
				const hidden = group.tasks.length - rows.length
				return (
					<section key={group.key} aria-label={group.label}>
						<GroupHeading
							group={group}
							withHint
							className="mb-2.5 text-[15px]"
						/>
						<ul className="m-0 list-none border-t p-0">
							{rows.map((task) => (
								<TaskRow
									key={task.id}
									task={task}
									agent={agentOf(task.agentId)}
									running={running.has(task.id)}
									showStatus={!group.status}
									decide={task.status === 'backlog'}
									deciding={deciding === task.id}
									onDecide={onDecide}
								/>
							))}
						</ul>
						{hidden > 0 ? (
							<button
								type="button"
								onClick={() => onExpand(group.key)}
								className="mt-2 min-h-8 rounded-sm px-1 text-[13px] font-medium text-link hover:text-foreground focus-visible:outline-2 focus-visible:outline-ring"
							>
								{hidden === 1 ? '1 autre' : `${hidden} autres`}
							</button>
						) : null}
					</section>
				)
			})}
		</div>
	)
}

interface BoardProps {
	groups: TaskGroup[]
	agentOf: (agentId: string | null) => AgentView
	running: ReadonlySet<string>
}

export function TasksBoard({ groups, agentOf, running }: BoardProps) {
	return (
		<div className="mt-5 min-h-72 flex-1 overflow-x-auto pb-2">
			<div className="grid h-full auto-cols-[minmax(240px,1fr)] grid-flow-col grid-rows-[minmax(0,1fr)] gap-3.5">
				{groups.map((group) => (
					<section
						key={group.key}
						aria-label={group.label}
						className="squircle flex min-h-0 min-w-0 flex-col rounded-xl bg-tile p-3"
					>
						<GroupHeading group={group} className="mx-1 mt-0.5 mb-3 text-sm" />
						<div className="-mx-1 -mb-1 flex min-h-0 flex-col gap-2 overflow-y-auto p-1">
							{group.tasks.length === 0 ? (
								<p className="m-0 px-1 text-[13px] text-muted-foreground">
									Aucune tâche
								</p>
							) : null}
							{group.tasks.map((task) => {
								const agent = agentOf(task.agentId)
								return (
									<Link
										key={task.id}
										to="/tasks/$taskId"
										params={{ taskId: taskPathId(task.id) }}
										className="squircle block shrink-0 rounded-md bg-card p-3 text-foreground shadow-[0_1px_0_var(--border)] outline-none hover:shadow-raised focus-visible:outline-2 focus-visible:outline-ring"
									>
										<span className="block font-mono text-[11.5px] text-muted-foreground">
											{task.shortId}
										</span>
										<span className="mt-1 line-clamp-2 block text-sm leading-[1.35] font-medium">
											{task.title}
										</span>
										<span className="mt-2.5 flex items-center gap-1.5 text-xs">
											<AgentLabel task={task} agent={agent} />
											<span className="ml-auto whitespace-nowrap text-muted-foreground">
												<TaskAge task={task} running={running.has(task.id)} />
											</span>
										</span>
									</Link>
								)
							})}
						</div>
					</section>
				))}
			</div>
		</div>
	)
}
