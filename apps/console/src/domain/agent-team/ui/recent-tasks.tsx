import { Link } from '@tanstack/react-router'
import { ArrowRight } from 'lucide-react'
import { DetailSection } from '#/domain/agent-team/ui/panel'
import { Empty } from '#/domain/agent-team/ui/rows'
import type { Task } from '#/domain/tasks/model'
import { taskPathId } from '#/domain/tasks/task-ids'
import { StatusIcon } from '#/domain/tasks/ui/status-icon'
import { formatDurationTrimmed } from '#/lib/format'

interface Props {
	tasks: ReadonlyArray<Task>
	total: number
	loading: boolean
	error: boolean
	period: number
	times: ReadonlyMap<string, number>
}

function TaskRow({
	task,
	time,
	longest,
}: {
	task: Task
	time: number
	longest: number
}) {
	return (
		<Link
			to="/tasks/$taskId"
			params={{ taskId: taskPathId(task.id) }}
			className="flex min-h-9 min-w-0 items-center gap-2.5 px-4 py-1 hover:bg-secondary/60 focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-ring"
		>
			<StatusIcon status={task.status} className="size-3.5" />
			<span className="min-w-0 flex-1 truncate" title={task.title}>
				{task.title}
			</span>
			<span className="flex w-44 shrink-0 items-center gap-2 max-sm:w-auto">
				<span
					aria-hidden="true"
					className="h-1.5 flex-1 overflow-hidden rounded-full bg-foreground/8 max-sm:hidden"
				>
					<span
						className="block h-full rounded-full bg-primary"
						style={{
							width: longest > 0 ? `${(time / longest) * 100}%` : 0,
							minWidth: time > 0 ? 4 : 0,
						}}
					/>
				</span>
				<span className="figures w-16 text-right text-[12.5px] whitespace-nowrap">
					{time > 0 ? formatDurationTrimmed(time) : '—'}
				</span>
			</span>
			<span className="w-20 shrink-0 text-right text-[12.5px] whitespace-nowrap text-muted-foreground max-sm:hidden">
				{task.age}
			</span>
		</Link>
	)
}

function Body({ tasks, total, loading, error, times }: Omit<Props, 'period'>) {
	if (error)
		return (
			<p role="alert" className="m-0 px-4 py-3 text-signal-danger">
				Impossible de charger les tâches.
			</p>
		)
	if (loading)
		return (
			<output className="m-0 block px-4 py-3 text-muted-foreground">
				Chargement des tâches…
			</output>
		)
	if (tasks.length === 0)
		return <Empty>Aucune tâche assignée à cet agent.</Empty>
	const longest = Math.max(...tasks.map((task) => times.get(task.id) ?? 0))
	const more = total - tasks.length
	return (
		<>
			<ul className="m-0 list-none p-0">
				{tasks.map((task) => (
					<li key={task.id} className="border-t first:border-t-0">
						<TaskRow
							task={task}
							time={times.get(task.id) ?? 0}
							longest={longest}
						/>
					</li>
				))}
			</ul>
			{more > 0 ? (
				<p className="m-0 border-t px-4 py-1.5 text-center text-[12.5px] text-muted-foreground">
					+{more} {more > 1 ? 'autres tâches' : 'autre tâche'}
				</p>
			) : null}
		</>
	)
}

export function RecentTasks({ period, ...body }: Props) {
	return (
		<DetailSection
			title="Tâches récentes"
			flush
			actions={
				<>
					<span className="max-sm:hidden">Temps passé sur {period} jours</span>
					<Link
						to="/tasks"
						search={{ vue: 'liste', q: '' }}
						className="inline-flex items-center gap-1"
					>
						Tout voir
						<ArrowRight aria-hidden="true" className="size-3.5" />
					</Link>
				</>
			}
		>
			<Body {...body} />
		</DetailSection>
	)
}
