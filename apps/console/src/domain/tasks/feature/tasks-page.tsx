import { Link, useNavigate } from '@tanstack/react-router'
import { Plus, Search, X } from 'lucide-react'
import { useMemo, useState } from 'react'
import { Notice, useNotice } from '#/components/layout/notice'
import { Page } from '#/components/layout/page'
import { PageHeader } from '#/components/layout/page-header'
import { SectionTitle } from '#/components/layout/section-title'
import { Button } from '#/components/ui/button'
import { FormSelect } from '#/components/ui/form-select'
import { Skeleton } from '#/components/ui/skeleton'
import { TextInput } from '#/components/ui/text-input'
import { useAgentOf } from '#/domain/tasks/feature/use-agent-of'
import { useRunningCardIds } from '#/domain/tasks/hooks/use-running-cards'
import { useLiveCards, useMoveCard } from '#/domain/tasks/hooks/use-tasks'
import { type Task, toTask } from '#/domain/tasks/model'
import {
	applyFilters,
	BOARD_STATUSES,
	filterTasks,
	groupTasks,
	NONE,
	STATUS_LABEL,
	sortTasks,
	type TaskGrouping,
	type TaskSort,
} from '#/domain/tasks/task-list'
import {
	DEFAULT_GROUPING,
	DEFAULT_SORT,
	filtersOf,
	type TasksSearch,
} from '#/domain/tasks/task-search'
import {
	type Decision,
	TasksBoard,
	TasksList,
} from '#/domain/tasks/ui/tasks-view'
import { useNow } from '#/hooks/use-now'
import { LOCALE } from '#/lib/format'
import { cn } from '#/lib/utils'

interface Props {
	search: TasksSearch
}

const MINUTE_MS = 60_000

const PILL =
	'squircle h-8 w-auto max-w-60 rounded-sm bg-card px-3 text-[13px] text-foreground'

const VIEW =
	'flex min-h-[30px] items-center rounded-sm px-3 text-[13px] text-foreground outline-none focus-visible:outline-2 focus-visible:outline-ring'

const GROUPING_CHOICE: Record<TaskGrouping, string> = {
	statut: 'Grouper : statut',
	agent: 'Grouper : agent',
	projet: 'Grouper : projet',
}

const SORT_CHOICE: Record<TaskSort, string> = {
	maj: 'Trier : mise à jour',
	creation: 'Trier : création',
	titre: 'Trier : titre',
	priorite: 'Trier : priorité',
}

const DECISION_NOTICE: Record<Decision, string> = {
	accept: 'Tâche validée',
	reject: 'Tâche rejetée',
}

function projectsOf(tasks: ReadonlyArray<Task>): Array<[string, string]> {
	const byId = new Map<string, string>()
	for (const t of tasks) if (t.projectId) byId.set(t.projectId, t.project)
	return [...byId].sort(([, a], [, b]) => a.localeCompare(b, LOCALE))
}

const count = (n: number) => (n === 1 ? '1 tâche' : `${n} tâches`)

export function TasksPage({ search }: Props) {
	const { vue: view, q: query } = search
	const sort = search.tri ?? DEFAULT_SORT
	const grouping = search.groupe ?? DEFAULT_GROUPING
	const filters = filtersOf(search)
	const cards = useLiveCards()
	const now = Math.max(useNow(true, MINUTE_MS), cards.dataUpdatedAt)
	const move = useMoveCard()
	const running = useRunningCardIds()
	const tasks = useMemo(
		() => (cards.data?.items ?? []).map((card) => toTask(card, now)),
		[cards.data, now],
	)
	const agentOf = useAgentOf()
	const navigate = useNavigate()
	const [text, setText] = useState(query)
	const [expanded, setExpanded] = useState<ReadonlySet<string>>(new Set())
	const [message, notify] = useNotice()
	const update = (patch: Partial<TasksSearch>) =>
		void navigate({
			to: '/tasks',
			search: { ...search, q: text, ...patch },
			replace: true,
		})
	const visible = sortTasks(
		applyFilters(
			filterTasks(tasks, text, (id) => agentOf(id).name),
			filters,
		),
		sort,
	)
	const board = view === 'tableau'
	const groups = groupTasks(visible, grouping, {
		agentName: (id) => agentOf(id).name,
		...(board
			? {
					keepEmpty: true,
					statuses: filters.status ? [filters.status] : BOARD_STATUSES,
				}
			: {}),
	})
	const agents = [
		...new Set(tasks.flatMap((t) => (t.agentId ? [t.agentId] : []))),
	]
		.map((id) => [id, agentOf(id).name] as const)
		.sort(([, a], [, b]) => a.localeCompare(b, LOCALE))
	const projects = projectsOf(tasks)
	const deciding = move.isPending
		? (move.variables?.path.card_id ?? null)
		: null

	const decide = (task: Task, decision: Decision) =>
		move.mutate(
			{
				path: { card_id: task.id },
				body: {
					expected_version: task.version,
					to: decision === 'accept' ? 'todo' : 'rejected',
				},
			},
			{
				onSuccess: () => notify(DECISION_NOTICE[decision]),
				onError: (error) =>
					notify(
						(error as { status?: number } | null)?.status === 409
							? 'Cette tâche a changé entre-temps, réessaie'
							: 'La décision a échoué',
					),
			},
		)

	return (
		<Page className={board ? 'min-h-0 flex-1 overflow-y-auto' : undefined}>
			<PageHeader
				title="Tâches"
				description="Ce que tes agents font, et ce qu'ils te proposent."
				actions={
					<Button asChild className="squircle h-[38px] rounded-md px-4 text-sm">
						<Link to="/tasks/nouvelle">
							<Plus aria-hidden="true" />
							Nouvelle tâche
						</Link>
					</Button>
				}
			/>
			<div className="-mt-1 flex flex-wrap items-center gap-2">
				<nav
					aria-label="Affichage"
					className="squircle flex rounded-md bg-secondary p-0.5"
				>
					<Link
						to="/tasks"
						search={{ ...search, vue: 'liste', q: text }}
						aria-current={board ? undefined : 'page'}
						className={cn(
							VIEW,
							board ? 'font-medium' : 'bg-card font-semibold shadow-sm',
						)}
					>
						Liste
					</Link>
					<Link
						to="/tasks"
						search={{ ...search, vue: 'tableau', q: text }}
						aria-current={board ? 'page' : undefined}
						className={cn(
							VIEW,
							board ? 'bg-card font-semibold shadow-sm' : 'font-medium',
						)}
					>
						Tableau
					</Link>
				</nav>
				<span className="w-2" />
				<FormSelect
					aria-label="Grouper par"
					className={PILL}
					value={grouping}
					onChange={(event) =>
						update({ groupe: event.target.value as TaskGrouping })
					}
				>
					{Object.entries(GROUPING_CHOICE).map(([value, label]) => (
						<option key={value} value={value}>
							{label}
						</option>
					))}
				</FormSelect>
				<FormSelect
					aria-label="Agent"
					className={PILL}
					value={filters.agent ?? ''}
					onChange={(event) =>
						update({ agent: event.target.value || undefined })
					}
				>
					<option value="">Agent</option>
					<option value={NONE}>Agent : non assignée</option>
					{agents.map(([id, name]) => (
						<option key={id} value={id}>
							{`Agent : ${name}`}
						</option>
					))}
				</FormSelect>
				<FormSelect
					aria-label="Projet"
					className={PILL}
					value={filters.project ?? ''}
					onChange={(event) =>
						update({ projet: event.target.value || undefined })
					}
				>
					<option value="">Projet</option>
					<option value={NONE}>Projet : aucun</option>
					{projects.map(([id, name]) => (
						<option key={id} value={id}>
							{`Projet : ${name}`}
						</option>
					))}
				</FormSelect>
				<FormSelect
					aria-label="Trier par"
					className={PILL}
					value={sort}
					onChange={(event) => update({ tri: event.target.value as TaskSort })}
				>
					{Object.entries(SORT_CHOICE).map(([value, label]) => (
						<option key={value} value={value}>
							{label}
						</option>
					))}
				</FormSelect>
				{filters.status ? (
					<button
						type="button"
						onClick={() => update({ statut: undefined })}
						className="squircle inline-flex h-8 items-center gap-1.5 rounded-sm border bg-card px-3 text-[13px] hover:bg-tile focus-visible:outline-2 focus-visible:outline-ring"
					>
						{`Statut : ${STATUS_LABEL[filters.status].toLowerCase()}`}
						<X aria-hidden="true" className="size-3.5" />
						<span className="sr-only">Retirer le filtre</span>
					</button>
				) : null}
				<span className="ml-auto flex items-center gap-3">
					<TextInput
						aria-label="Rechercher des tâches"
						placeholder="Rechercher…"
						leading={<Search aria-hidden="true" />}
						value={text}
						onChange={(event) => {
							const next = event.target.value
							setText(next)
							update({ q: next })
						}}
						wrapperClassName="w-48"
					/>
					{cards.data ? (
						<span className="text-[13px] whitespace-nowrap text-muted-foreground">
							{count(visible.length)}
						</span>
					) : null}
				</span>
			</div>
			{cards.isError ? (
				<div role="alert" className="mt-6">
					<SectionTitle
						title="Tâches indisponibles"
						description="Impossible de charger les tâches."
					/>
				</div>
			) : cards.isPending ? (
				<output className="mt-6 grid gap-2">
					<span className="sr-only">Chargement…</span>
					{['a', 'b', 'c', 'd'].map((key) => (
						<Skeleton key={key} className="h-12 rounded-sm" />
					))}
				</output>
			) : visible.length === 0 ? (
				<div className="mt-6">
					<SectionTitle
						title="Aucune tâche"
						description={
							tasks.length === 0
								? 'Crée une tâche pour la confier à un agent.'
								: 'Modifie la recherche ou les filtres.'
						}
					/>
				</div>
			) : board ? (
				<TasksBoard groups={groups} agentOf={agentOf} running={running} />
			) : (
				<TasksList
					groups={groups}
					agentOf={agentOf}
					running={running}
					expanded={expanded}
					onExpand={(key) => setExpanded(new Set(expanded).add(key))}
					deciding={deciding}
					onDecide={decide}
				/>
			)}
			<Notice message={message} />
		</Page>
	)
}
