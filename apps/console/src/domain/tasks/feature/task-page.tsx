import { type QueryClient, useQueryClient } from '@tanstack/react-query'
import { Link } from '@tanstack/react-router'
import {
	ArrowDown,
	ArrowUp,
	ClipboardList,
	Layers,
	PanelRight,
	RotateCcw,
} from 'lucide-react'
import {
	type ReactNode,
	useCallback,
	useEffect,
	useMemo,
	useState,
} from 'react'
import { createPortal } from 'react-dom'
import { EmptyState } from '#/components/layout/empty-state'
import { InlineAlert } from '#/components/layout/inline-alert'
import { useNotice } from '#/components/layout/notice'
import { Page } from '#/components/layout/page'
import { Button } from '#/components/ui/button'
import { Skeleton } from '#/components/ui/skeleton'
import { hueOf } from '#/domain/agent-team/agent-identity'
import { useTeamAgents } from '#/domain/agent-team/hooks/use-team-agents'
import { TaskPlanPanel } from '#/domain/approvals/feature/task-plan-panel'
import { TaskArtifactsPanel } from '#/domain/artifacts/feature/task-artifacts-panel'
import { useMe } from '#/domain/identity/hooks/use-me'
import { useProjects } from '#/domain/projects/hooks/use-projects'
import { RunAgentDialog } from '#/domain/tasks/feature/run-agent-dialog'
import {
	RunDetails,
	RunStatusPanel,
} from '#/domain/tasks/feature/run-status-panel'
import { SubtasksPanel } from '#/domain/tasks/feature/subtasks-panel'
import { useAgentOf } from '#/domain/tasks/feature/use-agent-of'
import {
	type AgentRunOutcome,
	cancelNotice,
	handoffNotice,
	takeHandoff,
} from '#/domain/tasks/handoff'
import { useInterruptCard } from '#/domain/tasks/hooks/use-agent-run'
import {
	useCancelRun,
	useIsCancelling,
} from '#/domain/tasks/hooks/use-cancel-run'
import { useRunningCardIds } from '#/domain/tasks/hooks/use-running-cards'
import {
	discardFailedComment,
	type PendingComment,
	useCard,
	useCards,
	useCommentCard,
	useMoveCard,
	useRetryComment,
	useUpdateCard,
} from '#/domain/tasks/hooks/use-tasks'
import {
	childrenOf,
	columnOfStatus,
	type TaskStatus,
	toTask,
} from '#/domain/tasks/model'
import {
	canRunAgent,
	isActiveRun,
	MAX_EXTRA_REPOSITORIES,
} from '#/domain/tasks/run-agent'
import { taskPathId } from '#/domain/tasks/task-ids'
import { STATUS_LABEL } from '#/domain/tasks/task-list'
import { AgentAvatar } from '#/domain/tasks/ui/agent-chip'
import { AgentMenu } from '#/domain/tasks/ui/agent-menu'
import { StopButton } from '#/domain/tasks/ui/agent-turn'
import { isAgentComment, placeRuns } from '#/domain/tasks/ui/agent-turn-model'
import { AttachMenu } from '#/domain/tasks/ui/attach-menu'
import { EditableTitle } from '#/domain/tasks/ui/editable-title'
import { PropertiesPanel } from '#/domain/tasks/ui/properties-panel'
import {
	RepositoryAvatar,
	RepositoryBadge,
} from '#/domain/tasks/ui/repository-label'
import { StatusIcon } from '#/domain/tasks/ui/status-icon'
import { useStickToBottom } from '#/domain/tasks/ui/stick-to-bottom'
import {
	type Speaker,
	Thread,
	ThreadMessage,
} from '#/domain/tasks/ui/task-thread'
import { Toast } from '#/domain/tasks/ui/toast'
import { cn } from '#/lib/utils'

interface Props {
	pathId: string
}

const ACCENT_BANNER =
	'border-[color-mix(in_srgb,var(--primary)_35%,var(--border))] bg-[color-mix(in_srgb,var(--primary)_9%,var(--card))]'

function Banner({
	icon: Icon,
	title,
	accent = false,
	plainTitle = false,
	action,
	children,
}: {
	icon: typeof Layers
	title: string
	accent?: boolean
	plainTitle?: boolean
	action?: ReactNode
	children: ReactNode
}) {
	return (
		<div
			className={cn(
				'flex items-center gap-2.5 rounded-lg border px-3 py-2',
				accent ? ACCENT_BANNER : 'bg-card',
			)}
		>
			<Icon aria-hidden="true" className="size-4 shrink-0" />
			<div className="min-w-0 flex-1">
				<b
					className={cn(
						'block font-semibold',
						plainTitle
							? 'text-foreground'
							: 'text-[color-mix(in_srgb,var(--primary)_80%,var(--foreground))]',
					)}
				>
					{title}
				</b>
				<span className="text-muted-foreground">{children}</span>
			</div>
			{action}
		</div>
	)
}

function useTopbarTarget(): HTMLElement | null {
	const [target, setTarget] = useState<HTMLElement | null>(null)
	useEffect(() => {
		setTarget(document.getElementById('topbar-actions'))
	}, [])
	return target
}

function NotFound() {
	return (
		<Page>
			<EmptyState
				icon={ClipboardList}
				title="Tâche introuvable"
				description="Cette tâche n'existe pas ou a été supprimée."
				action={
					<Button asChild variant="outline">
						<Link to="/tasks" search={{ vue: 'liste', q: '' }}>
							Retour aux tâches
						</Link>
					</Button>
				}
			/>
		</Page>
	)
}

export function TaskPage({ pathId }: Props) {
	const id = taskPathId(pathId)
	const detail = useCard(id)
	const cards = useCards()
	const move = useMoveCard()
	const update = useUpdateCard()
	const runningCards = useRunningCardIds()
	const team = useTeamAgents().data?.items
	const projects = useProjects(false).data?.items ?? []
	const me = useMe().data
	const comment = useCommentCard()
	const interrupt = useInterruptCard()
	const agentOf = useAgentOf()
	const [message, notify] = useNotice()
	const [draft, setDraft] = useState('')
	const [showProps, setShowProps] = useState(true)
	const [runId, setRunId] = useState<string | null>(null)
	const [runActive, setRunActive] = useState(false)
	const [dialogOpen, setDialogOpen] = useState(false)
	const client = useQueryClient()
	const cancel = useCancelRun()
	const retry = useRetryComment()
	const [stopFailure, setStopFailure] = useState<{
		runId: string
		message: string
	} | null>(null)
	const topbar = useTopbarTarget()
	const loadedRun = detail.data?.runs.find((r) => isActiveRun(r.status))
	const adoptedSettled =
		detail.data?.runs.some((r) => r.id === runId && !isActiveRun(r.status)) ??
		false
	const shownRun = runId && !adoptedSettled ? runId : (loadedRun?.id ?? null)
	const running = runActive || Boolean(loadedRun)
	const stoppable = running && shownRun !== null
	const cancelling = useIsCancelling(shownRun)
	const follow = useStickToBottom(running, pathId)
	const tasks = useMemo(
		() => (cards.data?.items ?? []).map((card) => toTask(card)),
		[cards.data],
	)

	const adopt = useCallback(
		(outcome: AgentRunOutcome | null | undefined) => {
			if (outcome?.run_id) {
				setRunId(outcome.run_id)
				setRunActive(true)
			}
			const notice = handoffNotice(outcome)
			if (notice) notify(notice)
		},
		[notify],
	)

	useEffect(() => {
		adopt(takeHandoff(id))
	}, [id, adopt])

	useEffect(() => {
		if (adoptedSettled) setRunActive(false)
	}, [adoptedSettled])

	const stop = useCallback(() => {
		if (!shownRun || !running) return
		const target = shownRun
		setStopFailure(null)
		cancel.mutate(
			{ runId: target, cardId: id },
			{
				onError: (error) => {
					const message = cancelNotice(error)
					if (message) setStopFailure({ runId: target, message })
					else void refreshRunAndCards(client)
				},
			},
		)
	}, [shownRun, running, cancel.mutate, id, client])

	useEffect(() => {
		if (!stoppable) return
		const onKey = (event: KeyboardEvent) => {
			if ((event.metaKey || event.ctrlKey) && event.key === '.') {
				event.preventDefault()
				if (!cancelling) stop()
			}
		}
		window.addEventListener('keydown', onKey)
		return () => window.removeEventListener('keydown', onKey)
	}, [stoppable, cancelling, stop])

	if (detail.isPending) {
		return (
			<div className="grid min-h-0 flex-1 grid-cols-[minmax(0,1fr)_256px] grid-rows-[minmax(0,1fr)] leading-[1.4]">
				<section className="flex min-h-0 min-w-0 flex-col">
					<output className="mx-auto grid w-full max-w-[820px] flex-1 content-start gap-3 px-5 pt-8 sm:px-8">
						<span className="sr-only">Chargement…</span>
						<Skeleton className="h-8 w-2/3 rounded-md" />
						<Skeleton className="h-24 rounded-md" />
					</output>
					<div className="mx-auto w-full max-w-[820px] px-5 pb-5 sm:px-8">
						<div className="h-[106px] rounded-2xl border bg-card shadow-sm" />
					</div>
				</section>
				<aside aria-hidden="true" className="border-l bg-card">
					<div className="flex h-9 items-center border-b pl-3 text-[13px] font-semibold">
						Propriétés
					</div>
				</aside>
			</div>
		)
	}
	if (detail.isError) {
		const status = (detail.error as { status?: number } | null)?.status
		if (status === 404 || status === 422) return <NotFound />
		return (
			<Page>
				<InlineAlert tone="danger">Impossible de charger la tâche.</InlineAlert>
			</Page>
		)
	}

	const task = toTask(detail.data.card)
	const comments: PendingComment[] = detail.data.comments
	const agent = agentOf(task.agentId)
	const parent = task.parentId
		? tasks.find((t) => t.id === task.parentId)
		: undefined
	const kids = childrenOf(tasks, task.id)
	const activeRun = detail.data.runs.find(
		(r) => r.id === shownRun && isActiveRun(r.status),
	)
	const activeStart = activeRun
		? Date.parse(activeRun.started_at ?? activeRun.created_at)
		: null
	const thread = placeRuns(comments, detail.data.runs)
	const runnable = canRunAgent(task.card.column, task.agentId !== null)
	const assignee = team?.find((a) => a.id === task.agentId)
	const repositories = task.card.repositories ?? []
	const repositoryGrants = assignee?.repository_grants ?? []

	const send = (interrupt: boolean) => {
		const body = draft.trim()
		if (!body) return
		setDraft('')
		comment
			.mutateAsync({
				path: { card_id: task.id },
				body: interrupt ? { body, interrupt: true } : { body },
			})
			.then((posted) => adopt(posted.agent_run))
			.catch(() => undefined)
		follow.scrollToBottom()
	}

	const sendNow = () => {
		interrupt
			.mutateAsync({ path: { card_id: task.id } })
			.then((answer) => adopt(answer.agent_run))
			.catch(() => notify("L'envoi immédiat a échoué"))
		follow.scrollToBottom()
	}

	const conflictOr = (fallback: string) => (error: unknown) =>
		notify(
			(error as { status?: number } | null)?.status === 409
				? 'Cette tâche a changé entre-temps, réessaie'
				: fallback,
		)

	const changeStatus = (status: TaskStatus) =>
		move.mutate(
			{
				path: { card_id: task.id },
				body: { to: columnOfStatus(status), expected_version: task.version },
			},
			{
				onSuccess: () => notify(`Statut : ${STATUS_LABEL[status]}`),
				onError: conflictOr('Le changement de statut a échoué'),
			},
		)

	const changeRepositories = (next: string[]) =>
		update.mutate(
			{
				path: { card_id: task.id },
				body: { repositories: next, expected_version: task.version },
			},
			{
				onSuccess: () => notify('Dépôts modifiés'),
				onError: conflictOr('Le changement de dépôts a échoué'),
			},
		)

	const changeProject = (projectId: string) =>
		update.mutate(
			{
				path: { card_id: task.id },
				body: { project_id: projectId || null, expected_version: task.version },
			},
			{
				onSuccess: () => notify('Projet modifié'),
				onError: conflictOr('Le changement de projet a échoué'),
			},
		)

	const changeTitle = (title: string) =>
		update.mutate(
			{
				path: { card_id: task.id },
				body: { title, expected_version: task.version },
			},
			{
				onSuccess: () => notify('Titre modifié'),
				onError: conflictOr('Le changement de titre a échoué'),
			},
		)

	const changeAssignee = (agentId: string | null) =>
		update.mutate(
			{
				path: { card_id: task.id },
				body: { assignee_agent_id: agentId, expected_version: task.version },
			},
			{
				onSuccess: (patched) => {
					notify(
						agentId
							? `Assignée à ${agentOf(agentId).name}`
							: 'Tâche désassignée',
					)
					adopt(patched.agent_run)
				},
				onError: conflictOr("Le changement d'assignation a échoué"),
			},
		)

	return (
		<>
			{topbar
				? createPortal(
						<button
							type="button"
							aria-label={
								showProps ? 'Masquer les propriétés' : 'Afficher les propriétés'
							}
							onClick={() => setShowProps(!showProps)}
							className="grid size-7 place-items-center rounded-md text-muted-foreground hover:bg-secondary hover:text-foreground"
						>
							<PanelRight aria-hidden="true" className="size-4" />
						</button>,
						topbar,
					)
				: null}
			<div
				className={cn(
					'grid min-h-0 flex-1 grid-rows-[minmax(0,1fr)] leading-[1.4]',
					showProps
						? 'grid-cols-[minmax(0,1fr)_256px]'
						: 'grid-cols-[minmax(0,1fr)]',
				)}
			>
				<section className="flex min-h-0 min-w-0 flex-col">
					<div ref={follow.scrollRef} className="flex-1 overflow-auto">
						<div
							ref={follow.contentRef}
							className="mx-auto grid w-full max-w-[820px] gap-6 px-5 pt-8 pb-6 sm:px-8"
						>
							<header className="grid gap-2">
								<div className="flex items-start gap-3">
									<StatusIcon
										status={
											runningCards.has(task.id) ? 'progress' : task.status
										}
										className="mt-[7px] size-[18px]"
									/>
									<EditableTitle
										title={task.title}
										pending={update.isPending}
										onSave={changeTitle}
									/>
									<span className="mt-1.5 shrink-0 font-mono text-[13px] text-muted-foreground">
										{task.shortId}
									</span>
									{runnable ? (
										<Button
											variant="outline"
											size="sm"
											onClick={() => setDialogOpen(true)}
											disabled={running}
											className="shrink-0"
										>
											<RotateCcw aria-hidden="true" className="size-3.5" />
											Relancer…
										</Button>
									) : null}
								</div>
								<div className="flex flex-wrap items-center gap-x-4 gap-y-1 pl-[30px] text-[13px] text-muted-foreground">
									<span>{STATUS_LABEL[task.status]}</span>
									{task.card.project ? (
										<span>{task.card.project.name}</span>
									) : null}
									{task.agentId ? (
										<span className="flex items-center gap-1.5">
											<AgentAvatar hue={agent.hue} size={16} />
											{agent.name}
										</span>
									) : null}
								</div>
							</header>
							{task.parentId ? (
								<Banner
									icon={Layers}
									title={`Déléguée par ${parent ? agentOf(parent.agentId).name : 'un agent'}`}
								>
									Sous-tâche de{' '}
									<Link
										to="/tasks/$taskId"
										params={{ taskId: taskPathId(task.parentId) }}
										className="text-primary"
									>
										{parent?.shortId ?? task.parentId.slice(0, 8)}
									</Link>
									. Le résultat remonte à l'agent parent.
								</Banner>
							) : null}
							<SubtasksPanel task={task} tasks={tasks} onNotify={notify} />
							<TaskArtifactsPanel cardId={task.id} />
							<Thread>
								{task.note ? (
									<ThreadMessage
										speaker={speakerOf(
											{
												author_subject: task.card.created_by_subject,
												author_actor: task.card.created_by_agent
													? `agent:${task.card.created_by_agent}`
													: null,
											},
											team,
											me,
											agentOf,
										)}
										body={task.note}
										at={task.card.created_at}
										plain
									/>
								) : null}
								{thread.map((item) =>
									item.type === 'run' ? (
										<RunDetails
											key={`run-${item.run.id}`}
											run={item.run}
											agent={agent}
										/>
									) : (
										<ThreadMessage
											key={item.comment.id}
											speaker={speakerOf(item.comment, team, me, agentOf)}
											body={item.comment.body}
											at={item.comment.created_at}
											delivery={
												item.comment.failed
													? 'failed'
													: item.comment.pending
														? 'pending'
														: undefined
											}
											queued={
												activeStart !== null &&
												!item.comment.failed &&
												!item.comment.interrupt &&
												!isAgentComment(item.comment) &&
												Date.parse(item.comment.created_at) > activeStart
											}
											onSendNow={sendNow}
											onRetry={() =>
												retry.mutate({
													cardId: task.id,
													tempId: item.comment.id,
												})
											}
											onDiscard={() => {
												discardFailedComment(client, task.id, item.comment.id)
											}}
										/>
									),
								)}
							</Thread>
							{shownRun ? (
								<RunStatusPanel
									key={shownRun}
									runId={shownRun}
									agent={agent}
									onActiveChange={setRunActive}
									onStop={stop}
									stopNotice={
										stopFailure?.runId === shownRun ? stopFailure.message : null
									}
								/>
							) : null}
							<TaskPlanPanel cardId={task.id} agentName={agent.name} />
						</div>
					</div>
					<div className="relative mx-auto w-full max-w-[820px] px-5 pb-5 sm:px-8">
						{running && !follow.atBottom ? (
							<button
								type="button"
								onClick={follow.scrollToBottom}
								className="absolute -top-11 left-1/2 z-10 inline-flex -translate-x-1/2 items-center gap-1.5 rounded-full border bg-card px-3 py-1.5 text-[13px] font-medium shadow-sm hover:bg-secondary"
							>
								<ArrowDown aria-hidden="true" className="size-3.5" />
								Aller en bas
							</button>
						) : null}
						<form
							onSubmit={(event) => {
								event.preventDefault()
								send(false)
							}}
							className="rounded-2xl border bg-card px-4 pt-3 pb-2.5 shadow-sm focus-within:border-[color-mix(in_srgb,var(--primary)_55%,var(--border))]"
						>
							<textarea
								aria-label="Message"
								placeholder={
									task.agentId
										? `Répondre à ${agent.name}… il reprend avec tout le fil`
										: 'Écrire un commentaire…'
								}
								value={draft}
								rows={2}
								onChange={(event) => setDraft(event.target.value)}
								onKeyDown={(event) => {
									if (event.key !== 'Enter' || event.nativeEvent.isComposing) {
										return
									}
									const modified = event.metaKey || event.ctrlKey
									if (modified || !event.shiftKey) {
										event.preventDefault()
										send(modified && event.shiftKey && stoppable)
									}
								}}
								className="block max-h-60 min-h-12 w-full resize-none border-0 bg-transparent p-0 text-[14.5px] outline-none field-sizing-content placeholder:text-muted-foreground"
							/>
							<div className="mt-2 flex flex-wrap items-center gap-2 text-[13px] text-muted-foreground">
								<AttachMenu
									projects={projects.map((p) => ({
										value: p.project.id,
										label: p.project.name,
									}))}
									project={task.card.project?.id ?? ''}
									onProject={changeProject}
									repositories={repositoryGrants.map((name) => ({
										value: name,
										label: name,
										icon: <RepositoryAvatar name={name} />,
									}))}
									repos={repositories}
									onRepos={changeRepositories}
									maxRepos={1 + MAX_EXTRA_REPOSITORIES}
								/>
								{task.card.project ? (
									<span className="inline-flex h-6 items-center rounded-full bg-secondary px-2 text-xs text-secondary-foreground">
										{task.card.project.name}
									</span>
								) : null}
								<RepositoryBadge
									repositories={repositories}
									onRemove={(name) =>
										changeRepositories(repositories.filter((r) => r !== name))
									}
								/>
								{agent.model ? (
									<span className="truncate">{agent.model}</span>
								) : null}
								<span className="ml-auto flex items-center gap-2">
									<AgentMenu
										agents={team ?? []}
										value={task.agentId ?? ''}
										onChange={changeAssignee}
									/>
									{stoppable ? (
										<StopButton cancelling={cancelling} onStop={stop} />
									) : null}
									{stoppable && draft.trim() ? (
										<button
											type="button"
											aria-keyshortcuts="Control+Shift+Enter Meta+Shift+Enter"
											title="Arrêter et envoyer (⌘ ⇧ Entrée)"
											disabled={cancelling}
											onClick={() => send(true)}
											className="h-8 rounded-full border px-3 text-[13px] font-medium text-foreground hover:bg-secondary disabled:opacity-60"
										>
											Arrêter et envoyer
										</button>
									) : null}
									<button
										type="submit"
										aria-label="Envoyer"
										aria-keyshortcuts="Control+Enter Meta+Enter"
										title="Envoyer (⌘ Entrée)"
										className="grid size-8 cursor-pointer place-items-center rounded-full bg-primary text-primary-foreground transition-opacity hover:opacity-90 disabled:cursor-not-allowed disabled:opacity-40"
									>
										<ArrowUp aria-hidden="true" className="size-4" />
									</button>
								</span>
							</div>
						</form>
					</div>
				</section>
				{showProps ? (
					<PropertiesPanel
						task={task}
						agent={agent}
						agents={(team ?? []).map((a) => ({
							id: a.id,
							name: agentOf(a.id).name,
						}))}
						subtasks={kids}
						busy={move.isPending}
						assigning={update.isPending}
						running={running}
						onStatus={changeStatus}
						onAssign={changeAssignee}
						onClose={() => setShowProps(false)}
					/>
				) : null}
			</div>
			{runnable && task.agentId ? (
				<RunAgentDialog
					key={`${task.agentId}:${repositoryGrants.join(',')}`}
					cardId={task.id}
					version={task.version}
					agentId={task.agentId}
					agentName={agent.name}
					repositoryGrants={repositoryGrants}
					hasConnectors={(assignee?.connector_grants.length ?? 0) > 0}
					taskText={`${task.title}\n${task.note ?? ''}`}
					open={dialogOpen}
					onOpenChange={setDialogOpen}
					onStarted={(id) => {
						setRunId(id)
						setRunActive(true)
					}}
				/>
			) : null}
			<Toast message={message} />
		</>
	)
}

function refreshRunAndCards(client: QueryClient) {
	return client.invalidateQueries({
		predicate: (query) => {
			const [key] = query.queryKey as [{ _id?: string }?]
			const id = key?._id ?? ''
			return id.startsWith('/api/v1/runs') || id.startsWith('/api/v1/cards')
		},
	})
}

function speakerOf(
	comment: { author_actor?: string | null; author_subject: string },
	team: ReadonlyArray<{ id: string; slug: string }> | undefined,
	me:
		| {
				subject: string
				display_name?: string | null
				username?: string | null
		  }
		| undefined,
	agentOf: (id: string | null) => { name: string; hue: number },
): Speaker {
	const actor = comment.author_actor
	if (actor?.startsWith('agent:')) {
		const slug = actor.slice('agent:'.length)
		const member = team?.find((a) => a.slug === slug)
		if (member) {
			const shown = agentOf(member.id)
			return { kind: 'agent', name: shown.name, hue: shown.hue }
		}
		return { kind: 'agent', name: slug, hue: hueOf(slug) }
	}
	if (actor) return { kind: 'human', name: actor, mine: false }
	if (me && comment.author_subject === me.subject) {
		return {
			kind: 'human',
			name: me.display_name || me.username || 'Moi',
			mine: true,
		}
	}
	return { kind: 'human', name: 'Membre', mine: false }
}
