import { type QueryClient, useQueryClient } from '@tanstack/react-query'
import { Link, useNavigate } from '@tanstack/react-router'
import {
	ArrowDown,
	ArrowLeft,
	ClipboardList,
	Ellipsis,
	Folder,
	Layers,
	Plug,
	RotateCcw,
	Trash2,
} from 'lucide-react'
import {
	type ReactNode,
	useCallback,
	useEffect,
	useMemo,
	useState,
} from 'react'
import { EmptyState } from '#/components/layout/empty-state'
import { InlineAlert } from '#/components/layout/inline-alert'
import { Notice, useNotice } from '#/components/layout/notice'
import { Page } from '#/components/layout/page'
import { Button } from '#/components/ui/button'
import {
	DropdownMenu,
	DropdownMenuContent,
	DropdownMenuItem,
	DropdownMenuTrigger,
} from '#/components/ui/dropdown-menu'
import { Skeleton } from '#/components/ui/skeleton'
import { hueOf } from '#/domain/agent-team/agent-identity'
import { useTeamAgents } from '#/domain/agent-team/hooks/use-team-agents'
import { useActiveRuns } from '#/domain/dashboard/hooks/use-dashboard-data'
import { useMe } from '#/domain/identity/hooks/use-me'
import { useGithubRepositoryChoices } from '#/domain/integrations/hooks/use-github'
import { InterveneCardFlow } from '#/domain/integrations/intervene/intervene-card-flow'
import { CardJournal } from '#/domain/integrations/journal/card-journal'
import { useMembers } from '#/domain/organization/hooks/use-members'
import { useClients, useProjects } from '#/domain/projects/hooks/use-projects'
import { ConfirmDialog } from '#/domain/routines/ui/confirm-dialog'
import { deleteTaskMessage } from '#/domain/tasks/attachments'
import {
	RunDetails,
	RunStatusPanel,
} from '#/domain/tasks/feature/run-status-panel'
import {
	TaskConsent,
	useTaskConsents,
} from '#/domain/tasks/feature/task-consent'
import { TaskIssueTriage } from '#/domain/tasks/feature/task-issue-triage'
import { TaskSession } from '#/domain/tasks/feature/task-session'
import { useAgentOf } from '#/domain/tasks/feature/use-agent-of'
import {
	type AgentRunOutcome,
	cancelNotice,
	handoffNotice,
	takeHandoff,
} from '#/domain/tasks/handoff'
import {
	useChangeCardAgent,
	useInterruptCard,
	useRefreshCard,
	useRunCardAgent,
} from '#/domain/tasks/hooks/use-agent-run'
import { useAttachmentDrafts } from '#/domain/tasks/hooks/use-attachment-drafts'
import {
	useCancelRun,
	useIsCancelling,
} from '#/domain/tasks/hooks/use-cancel-run'
import { cardDetailFilters } from '#/domain/tasks/hooks/use-comment-thread'
import { useRunModels } from '#/domain/tasks/hooks/use-run-models'
import { useRunningCardIds } from '#/domain/tasks/hooks/use-running-cards'
import {
	discardFailedComment,
	type PendingComment,
	useCard,
	useCards,
	useCommentCard,
	useDeleteCard,
	useRetryComment,
	useUpdateCard,
} from '#/domain/tasks/hooks/use-tasks'
import { childrenOf, toTask } from '#/domain/tasks/model'
import { cardPullRequest } from '#/domain/tasks/pull-request'
import {
	repositoryOffer,
	sameRepository,
} from '#/domain/tasks/repository-offer'
import { changeAgentError, routingLine } from '#/domain/tasks/routing'
import {
	canRunAgent,
	describeRunError,
	initialRunPlan,
	isActiveRun,
	runIconStatus,
	runRequest,
	withPrimary,
} from '#/domain/tasks/run-agent'
import { taskPathId } from '#/domain/tasks/task-ids'
import { AgentMenu } from '#/domain/tasks/ui/agent-menu'
import { StopButton } from '#/domain/tasks/ui/agent-turn'
import { isAgentComment, placeRuns } from '#/domain/tasks/ui/agent-turn-model'
import { AttachMenu } from '#/domain/tasks/ui/attach-menu'
import { DraftChips } from '#/domain/tasks/ui/attachment-chips'
import type { CardPatch } from '#/domain/tasks/ui/card-fields'
import {
	Composer,
	ComposerChip,
	ComposerChips,
} from '#/domain/tasks/ui/composer'
import { fileGestures } from '#/domain/tasks/ui/composer-files'
import { DiffNoteDrafts } from '#/domain/tasks/ui/diff-notes'
import { EditableTitle } from '#/domain/tasks/ui/editable-title'
import { FixCiButton } from '#/domain/tasks/ui/fix-ci-button'
import { RepositoryChips } from '#/domain/tasks/ui/repository-chips'
import { RoutingLine } from '#/domain/tasks/ui/routing-line'
import { StatusPill } from '#/domain/tasks/ui/status-icon'
import { useStickToBottom } from '#/domain/tasks/ui/stick-to-bottom'
import { TaskDetails } from '#/domain/tasks/ui/task-details'
import {
	type Speaker,
	Thread,
	ThreadMessage,
} from '#/domain/tasks/ui/task-thread'
import { cn } from '#/lib/utils'

interface Props {
	pathId: string
}

function Banner({
	icon: Icon,
	title,
	children,
}: {
	icon: typeof Layers
	title: string
	children: ReactNode
}) {
	return (
		<div className="squircle flex items-center gap-2.5 rounded-xl bg-tile px-3.5 py-2.5 text-[13px]">
			<Icon aria-hidden="true" className="size-4 shrink-0" />
			<div className="min-w-0 flex-1">
				<b className="block font-semibold">{title}</b>
				<span className="text-muted-foreground">{children}</span>
			</div>
		</div>
	)
}

const COLUMN = 'mx-auto w-full max-w-[720px] px-5 sm:px-12'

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
	const update = useUpdateCard()
	const runningCards = useRunningCardIds()
	const team = useTeamAgents().data?.items
	const projects = useProjects(false).data?.items ?? []
	const me = useMe().data
	const members = useMembers().data?.items
	const clientList = useClients().data?.items
	const comment = useCommentCard()
	const files = useAttachmentDrafts()
	const installation = useGithubRepositoryChoices()
	const deleteCard = useDeleteCard()
	const navigate = useNavigate()
	const [confirmDelete, setConfirmDelete] = useState(false)
	const [intervening, setIntervening] = useState(false)
	const interrupt = useInterruptCard()
	const relaunch = useRunCardAgent()
	const changeAgent = useChangeCardAgent()
	const refresh = useRefreshCard()
	const agentOf = useAgentOf()
	const models = useRunModels()
	const [message, notify] = useNotice()
	const consents = useTaskConsents(id)
	const activeRuns = useActiveRuns().data?.items
	const [draft, setDraft] = useState('')
	const [runId, setRunId] = useState<string | null>(null)
	const [runActive, setRunActive] = useState(false)
	const client = useQueryClient()
	const cancel = useCancelRun()
	const retry = useRetryComment()
	const [stopFailure, setStopFailure] = useState<{
		runId: string
		message: string
	} | null>(null)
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
			<div className="grid min-h-0 flex-1 grid-cols-[minmax(0,1fr)] grid-rows-[minmax(0,1fr)] lg:grid-cols-[minmax(0,1fr)_320px]">
				<section className="flex min-h-0 min-w-0 flex-col">
					<output
						className={cn(COLUMN, 'grid flex-1 content-start gap-3 pt-8')}
					>
						<span className="sr-only">Chargement…</span>
						<Skeleton className="h-4 w-20 rounded-md" />
						<Skeleton className="h-9 w-2/3 rounded-md" />
						<Skeleton className="mt-5 h-24 rounded-xl" />
					</output>
					<div className={cn(COLUMN, 'pb-5')}>
						<div className="squircle h-[106px] rounded-xl border bg-card" />
					</div>
				</section>
				<aside
					aria-hidden="true"
					className="hidden border-l px-7 py-8 lg:block"
				>
					<div className="text-[13px] font-semibold text-muted-foreground">
						Détails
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
	const assigned = agentOf(task.agentId)
	const agent = { ...assigned, model: task.card.model ?? assigned.model }
	const generalist = team?.find((a) => a.generalist)
	const parent = task.parentId
		? tasks.find((t) => t.id === task.parentId)
		: undefined
	const kids = childrenOf(tasks, task.id)
	const latestRun = [...detail.data.runs].sort(
		(a, b) => Date.parse(b.created_at) - Date.parse(a.created_at),
	)[0]
	const failedRun =
		latestRun?.status === 'failed' && !isActiveRun(latestRun.status)
			? latestRun
			: undefined
	const activeRun = detail.data.runs.find(
		(r) => r.id === shownRun && isActiveRun(r.status),
	)
	const activeStart = activeRun
		? Date.parse(activeRun.started_at ?? activeRun.created_at)
		: null
	const thread = placeRuns(comments, detail.data.runs)
	const runnable = canRunAgent(task.card.column, task.agentId !== null)
	const pullRequest = cardPullRequest(comments)
	const relaunchable = Boolean(failedRun) && !running && runnable
	const fixable = pullRequest !== null && !running && task.agentId !== null
	const assignee = team?.find((a) => a.id === task.agentId)
	const repositories = task.card.repositories ?? []
	const repositoryGrants = assignee?.repository_grants ?? []
	const offer = repositoryOffer({
		state: installation,
		agent: assignee,
		chosen: repositories,
		restricted: task.card.created_by_agent?.startsWith('agent:') ?? false,
	})
	const author = speakerOf(
		{
			author_subject: task.card.created_by_subject,
			author_actor: task.card.created_by_agent
				? `agent:${task.card.created_by_agent}`
				: null,
		},
		team,
		me,
		agentOf,
	)
	const usage = activeRuns?.find((r) => r.run.card_id === task.id)
	const routing = detail.data.routing
	const routed = routing
		? routingLine(routing, (agentId) => agentOf(agentId).fullName)
		: null

	const send = (interrupt: boolean) => {
		const body = draft.trim()
		if (!body || files.pending) return
		const ids = files.ids
		setDraft('')
		files.reset()
		comment
			.mutateAsync({
				path: { card_id: task.id },
				body: {
					body,
					...(interrupt ? { interrupt: true } : {}),
					...(ids.length > 0 ? { attachment_ids: ids } : {}),
				},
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

	const relaunchRun = () => {
		const plan = initialRunPlan(
			repositoryGrants,
			(assignee?.connector_grants.length ?? 0) > 0,
			`${task.title}\n${task.note ?? ''}`,
		)
		const [chosen, ...extras] = repositories
		const last = repositoryGrants.find((name) =>
			sameRepository(name, failedRun?.repository ?? ''),
		)
		const request = runRequest(
			chosen
				? {
						...plan,
						target: 'repository',
						repository: chosen,
						extraRepositories: extras,
					}
				: last
					? withPrimary(plan, last, repositoryGrants)
					: plan,
			task.version,
		)
		relaunch.mutate(
			{ path: { card_id: task.id }, body: request },
			{
				onSuccess: (started) => adopt({ run_id: started.run_id }),
				onError: (error) => {
					const info = describeRunError(error, {
						allowWrites: request.allow_writes === true,
					})
					notify(info.message)
					if (info.stale) refresh()
				},
			},
		)
		follow.scrollToBottom()
	}

	const conflictOr = (fallback: string) => (error: unknown) =>
		notify(
			(error as { status?: number } | null)?.status === 409
				? 'Cette tâche a changé entre-temps, réessaie'
				: fallback,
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

	const removeTask = () =>
		deleteCard.mutate(
			{ path: { card_id: task.id } },
			{
				onSuccess: () => {
					void navigate({ to: '/tasks', search: { vue: 'liste', q: '' } })
					client.removeQueries(cardDetailFilters(task.id))
				},
				onError: (error) => notify(deleteTaskMessage(error)),
			},
		)

	const patchCard = (patch: CardPatch) =>
		update.mutate(
			{
				path: { card_id: task.id },
				body: { ...patch, expected_version: task.version },
			},
			{ onError: conflictOr("L'enregistrement a échoué") },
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

	const changeRoutedAgent = (agentId: string) =>
		changeAgent.mutate(
			{ path: { card_id: task.id }, body: { agent_id: agentId } },
			{
				onSuccess: (changed) => {
					notify(`Confiée à ${agentOf(agentId).name}`)
					adopt(changed.agent_run)
					void refresh()
				},
				onError: (error) => notify(changeAgentError(error)),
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

	const changeModel = (model: string | null) => {
		if (!generalist) return
		const kept = task.agentId === generalist.id
		update.mutate(
			{
				path: { card_id: task.id },
				body: {
					...(kept ? {} : { assignee_agent_id: generalist.id }),
					model,
					expected_version: task.version,
				},
			},
			{
				onSuccess: (patched) => {
					notify(
						kept
							? 'Modèle modifié, à partir du prochain message'
							: `Assignée à ${agentOf(generalist.id).name}`,
					)
					adopt(patched.agent_run)
				},
				onError: (error) =>
					(error as { code?: string } | null)?.code === 'model_not_available'
						? notify("Ce modèle n'est servi par aucun fournisseur connecté")
						: conflictOr('Le changement de modèle a échoué')(error),
			},
		)
	}

	return (
		<>
			<div className="grid min-h-0 flex-1 grid-cols-[minmax(0,1fr)] grid-rows-[minmax(0,1fr)] leading-[1.4] lg:grid-cols-[minmax(0,1fr)_minmax(280px,340px)]">
				<section className="flex min-h-0 min-w-0 flex-col">
					<div ref={follow.scrollRef} className="flex-1 overflow-auto">
						<div
							ref={follow.contentRef}
							className={cn(COLUMN, 'grid gap-5 pt-8 pb-8')}
						>
							<header className="grid gap-2">
								<Link
									to="/tasks"
									search={{ vue: 'liste', q: '' }}
									className="inline-flex w-fit items-center gap-1 rounded-md text-[13px] text-muted-foreground hover:text-foreground focus-visible:outline-2 focus-visible:outline-ring"
								>
									<ArrowLeft aria-hidden="true" className="size-3.5" />
									Tâches
								</Link>
								<div className="mt-1 flex items-center gap-2.5 font-mono text-xs text-muted-foreground">
									{task.shortId}
									<StatusPill
										status={
											runningCards.has(task.id)
												? 'progress'
												: runIconStatus(task.status, latestRun)
										}
									/>
								</div>
								<div className="flex items-start gap-3">
									<EditableTitle
										title={task.title}
										pending={update.isPending}
										onSave={changeTitle}
									/>
									<DropdownMenu>
										<DropdownMenuTrigger
											aria-label="Actions de la tâche"
											className="mt-1 grid size-8 shrink-0 cursor-pointer place-items-center rounded-sm text-muted-foreground hover:bg-secondary hover:text-foreground focus-visible:outline-2 focus-visible:outline-ring"
										>
											<Ellipsis aria-hidden="true" className="size-4" />
										</DropdownMenuTrigger>
										<DropdownMenuContent align="end" className="w-48">
											<DropdownMenuItem
												disabled={!task.card.client}
												onSelect={() => setIntervening(true)}
											>
												<Plug aria-hidden="true" />
												Intervenir
											</DropdownMenuItem>
											<DropdownMenuItem
												variant="destructive"
												onSelect={() => setConfirmDelete(true)}
											>
												<Trash2 aria-hidden="true" />
												Supprimer la tâche
											</DropdownMenuItem>
										</DropdownMenuContent>
									</DropdownMenu>
								</div>
								<TaskSession
									cardId={task.id}
									agentId={task.agentId}
									agentName={(agentId) => agentOf(agentId).name}
									running={running}
									notify={notify}
								/>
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
										className="text-primary-ink"
									>
										{parent?.shortId ?? task.parentId.slice(0, 8)}
									</Link>
									. Le résultat remonte à l'agent parent.
								</Banner>
							) : null}
							{routed ? (
								<RoutingLine
									agentName={agentOf(routed.agentId).fullName}
									detail={routed.detail}
									agents={(team ?? []).filter((a) => !a.paused)}
									currentId={task.agentId ?? routed.agentId}
									pending={changeAgent.isPending}
									onChange={changeRoutedAgent}
								/>
							) : null}
							<Thread>
								{task.note ? (
									<ThreadMessage
										speaker={author}
										body={task.note}
										at={task.card.created_at}
										attachments={task.card.attachments}
									/>
								) : null}
								{thread.map((item) =>
									item.type === 'run' ? (
										<RunDetails key={`run-${item.run.id}`} run={item.run} />
									) : (
										<ThreadMessage
											key={item.comment.id}
											speaker={speakerOf(item.comment, team, me, agentOf)}
											body={item.comment.body}
											at={item.comment.created_at}
											attachments={item.comment.attachments}
											activity={
												item.runs.length > 0
													? item.runs.map((run) => (
															<RunDetails key={run.id} run={run} inline />
														))
													: undefined
											}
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
							{relaunchable || fixable ? (
								<div className="flex flex-wrap gap-2 pl-[50px]">
									{relaunchable ? (
										<Button
											variant="outline"
											size="sm"
											onClick={relaunchRun}
											disabled={relaunch.isPending}
										>
											<RotateCcw aria-hidden="true" className="size-3.5" />
											Relancer
										</Button>
									) : null}
									{fixable ? (
										<FixCiButton
											cardId={task.id}
											onStarted={(started) => {
												adopt({ run_id: started })
												follow.scrollToBottom()
											}}
											onError={notify}
										/>
									) : null}
								</div>
							) : null}
							<DiffNoteDrafts
								cardId={task.id}
								onSent={adopt}
								className="ml-[50px]"
							/>
							<TaskIssueTriage
								cardId={task.id}
								runId={latestRun?.id ?? null}
								runSettled={latestRun ? !isActiveRun(latestRun.status) : false}
								projectId={task.card.project?.id ?? null}
								cardRepositories={repositories}
							/>
							<TaskConsent cardId={task.id} />
							<CardJournal
								cardId={task.id}
								polling={detail.data.runs.some((r) => isActiveRun(r.status))}
							/>
						</div>
					</div>
					<div className={cn(COLUMN, 'relative pb-5')}>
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
						<Composer
							label="Message"
							placeholder={
								task.agentId
									? `Répondre à ${agent.name}… il reprend avec tout le fil`
									: 'Écrire un commentaire…'
							}
							value={draft}
							onValueChange={setDraft}
							onSubmit={() => send(false)}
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
							submitLabel="Envoyer"
							submitDisabled={files.pending}
							submitShortcuts="Control+Enter Meta+Enter"
							submitTitle="Envoyer (⌘ Entrée)"
							{...fileGestures(files.add)}
							chips={
								<>
									<DraftChips
										drafts={files.drafts}
										notice={files.notice}
										onRemove={files.remove}
									/>
									{task.card.project || repositories.length > 0 ? (
										<ComposerChips>
											{task.card.project ? (
												<ComposerChip
													icon={<Folder aria-hidden="true" />}
													label={`Projet ${task.card.project.name}`}
												/>
											) : null}
											<RepositoryChips
												repositories={repositories}
												onChange={changeRepositories}
											/>
										</ComposerChips>
									) : null}
								</>
							}
							attach={
								<AttachMenu
									projects={projects.map((p) => ({
										value: p.project.id,
										label: p.project.name,
									}))}
									project={task.card.project?.id ?? ''}
									onProject={changeProject}
									repositories={offer}
									repos={repositories}
									onRepos={changeRepositories}
									onFiles={files.add}
								/>
							}
							agent={
								<AgentMenu
									agents={team ?? []}
									value={task.agentId ?? ''}
									onChange={changeAssignee}
									models={generalist ? models : undefined}
									runModel={task.card.model}
									onRunModel={changeModel}
								/>
							}
							model={agent.model}
							actions={
								<>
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
											className="squircle h-[34px] rounded-md border px-3 text-[13px] font-medium text-foreground hover:bg-tile disabled:opacity-60"
										>
											Arrêter et envoyer
										</button>
									) : null}
								</>
							}
						/>
					</div>
				</section>
				<div className="hidden min-h-0 overflow-auto border-l px-7 py-8 lg:block">
					<TaskDetails
						task={task}
						agent={task.agentId ? agent : null}
						author={author.name}
						parentShortId={parent?.shortId ?? null}
						subtasks={kids}
						startedAt={latestRun?.started_at ?? null}
						usage={
							usage
								? {
										tokens: usage.input_tokens + usage.output_tokens,
										costMicros: usage.cost_micros,
									}
								: null
						}
						grants={
							assignee
								? {
										repositories: assignee.repository_grants.length,
										connectors: assignee.connector_grants.length,
									}
								: null
						}
						pendingDecisions={consents.length}
						members={members ?? []}
						clients={(clientList ?? []).map((item) => item.client)}
						onPatch={patchCard}
					/>
				</div>
			</div>
			<ConfirmDialog
				open={confirmDelete}
				title="Supprimer la tâche ?"
				description="La tâche, ses commentaires et ses pièces jointes seront supprimés définitivement."
				confirmLabel="Supprimer la tâche"
				onOpenChange={setConfirmDelete}
				onConfirm={removeTask}
			/>
			{intervening ? (
				<InterveneCardFlow
					card={task.card}
					onClose={() => setIntervening(false)}
					onStarted={(startedRunId) => {
						setIntervening(false)
						adopt({ run_id: startedRunId })
						notify('Intervention lancée')
					}}
				/>
			) : null}
			<Notice message={message} />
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
