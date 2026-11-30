import { useNavigate } from '@tanstack/react-router'
import { ArrowUp, X } from 'lucide-react'
import { useState } from 'react'
import { useDefaultAgent } from '#/domain/agent-team/hooks/use-default-agent'
import { useTeamAgents } from '#/domain/agent-team/hooks/use-team-agents'
import { useProjects } from '#/domain/projects/hooks/use-projects'
import { rememberHandoff } from '#/domain/tasks/handoff'
import { useAttachmentDrafts } from '#/domain/tasks/hooks/use-attachment-drafts'
import { useCreateCard } from '#/domain/tasks/hooks/use-tasks'
import { MAX_EXTRA_REPOSITORIES } from '#/domain/tasks/run-agent'
import { taskPathId } from '#/domain/tasks/task-ids'
import { AgentAvatar } from '#/domain/tasks/ui/agent-chip'
import { AgentMenu } from '#/domain/tasks/ui/agent-menu'
import { AttachMenu } from '#/domain/tasks/ui/attach-menu'
import { DraftChips } from '#/domain/tasks/ui/attachment-chips'
import { fileGestures } from '#/domain/tasks/ui/composer-files'
import {
	RepositoryAvatar,
	RepositoryBadge,
} from '#/domain/tasks/ui/repository-label'

interface Props {
	/** L'agent à préselectionner, sinon l'agent par défaut de l'organisation. */
	agentId?: string
}

const TITLE_WORDS = 6

/** Le titre d'une tâche : les premiers mots de la demande, suivis de « … » si elle est plus longue. */
function titleOf(request: string): string {
	const words = request.trim().split(/\s+/)
	const head = words.slice(0, TITLE_WORDS).join(' ')
	return words.length > TITLE_WORDS ? `${head}…` : head
}

function createError(error: unknown): string {
	const status = (error as { status?: number } | null)?.status
	if (status === 403) return "Tu n'as pas le droit de créer des tâches."
	if (status === 422) return 'Les informations de la tâche sont invalides.'
	return 'La création a échoué. Réessaie.'
}

function Chip({
	label,
	onRemove,
	icon,
}: {
	label: string
	onRemove: () => void
	icon?: React.ReactNode
}) {
	return (
		<span className="inline-flex h-6 max-w-full items-center gap-1.5 rounded-full bg-secondary pr-1 pl-2 text-xs text-secondary-foreground">
			{icon}
			<span className="truncate">{label}</span>
			<button
				type="button"
				aria-label={`Retirer ${label}`}
				onClick={onRemove}
				className="grid size-4 cursor-pointer place-items-center rounded-full text-muted-foreground hover:bg-foreground/10 hover:text-foreground"
			>
				<X aria-hidden="true" className="size-3" />
			</button>
		</span>
	)
}

/** Une nouvelle tâche : on écrit sa demande comme dans un chat, l'agent la prend aussitôt. */
export function NewTaskPage({ agentId }: Props) {
	const agents = useTeamAgents().data?.items ?? []
	const projects = useProjects(false).data?.items ?? []
	const defaultAgent = useDefaultAgent().data?.agent_id ?? undefined
	const create = useCreateCard()
	const files = useAttachmentDrafts()
	const navigate = useNavigate()
	const [text, setText] = useState('')
	const [picked, setPicked] = useState<string | null>(null)
	const [projectId, setProjectId] = useState('')
	const [repos, setRepos] = useState<string[]>([])

	const chosenId =
		picked ??
		agentId ??
		defaultAgent ??
		(agents.length === 1 ? agents[0]?.id : undefined) ??
		''
	const agent = agents.find((a) => a.id === chosenId)
	const grants =
		agent && agent.connector_grants.length === 0 ? agent.repository_grants : []
	const project = projects.find((p) => p.project.id === projectId)?.project
	const ready = text.trim() !== '' && agent !== undefined && !files.pending

	const send = () => {
		const request = text.trim()
		if (!ready || !agent || create.isPending) return
		const [repository, ...extras] = grants.length > 1 ? repos : []
		create.mutate(
			{
				body: {
					title: titleOf(request),
					description: request,
					priority: 'normal',
					assignee_agent_id: agent.id,
					project_id: projectId || null,
					parent_id: null,
					repository: repository || null,
					...(extras.length > 0 ? { extra_repositories: extras } : {}),
					...(files.ids.length > 0 ? { attachment_ids: files.ids } : {}),
				},
			},
			{
				onSuccess: (card) => {
					files.reset()
					rememberHandoff(card.id, card.agent_run)
					void navigate({
						to: '/tasks/$taskId',
						params: { taskId: taskPathId(card.id) },
					})
				},
			},
		)
	}

	return (
		<div className="grid min-h-0 flex-1 grid-cols-[minmax(0,1fr)_256px] leading-[1.4]">
			<section className="flex min-h-0 min-w-0 flex-col">
				<div className="flex-1" />
				<div className="relative mx-auto w-full max-w-[820px] px-5 pb-5 sm:px-8">
					<div className="mb-5 grid gap-3">
						{agent ? <AgentAvatar hue={agent.hue} size={44} /> : null}
						<h1 className="m-0 text-[26px] leading-tight font-semibold tracking-[-0.01em]">
							{agent
								? `Que veux-tu confier à ${agent.name} ?`
								: 'Que veux-tu confier à ton équipe ?'}
						</h1>
					</div>
					<form
						aria-label="Nouvelle tâche"
						onSubmit={(event) => {
							event.preventDefault()
							send()
						}}
						{...fileGestures(files.add)}
						className="rounded-2xl border bg-card px-4 pt-3 pb-2.5 shadow-sm focus-within:border-[color-mix(in_srgb,var(--primary)_55%,var(--border))]"
					>
						<DraftChips
							drafts={files.drafts}
							notice={files.notice}
							onRemove={files.remove}
						/>
						<textarea
							aria-label="Demande"
							// biome-ignore lint/a11y/noAutofocus: la demande est la seule chose à écrire sur cette page
							autoFocus
							placeholder="Décris ce que tu veux : contexte, contraintes, résultat attendu"
							value={text}
							rows={2}
							onChange={(event) => setText(event.target.value)}
							onKeyDown={(event) => {
								if (event.key !== 'Enter' || event.nativeEvent.isComposing)
									return
								if (event.shiftKey) return
								event.preventDefault()
								send()
							}}
							className="block max-h-60 min-h-12 w-full resize-none border-0 bg-transparent p-0 text-[14.5px] outline-none field-sizing-content placeholder:text-muted-foreground"
						/>
						<div className="mt-2 flex flex-wrap items-center gap-2 text-[13px] text-muted-foreground">
							<AttachMenu
								projects={projects.map((p) => ({
									value: p.project.id,
									label: p.project.name,
								}))}
								project={projectId}
								onProject={setProjectId}
								repositories={
									grants.length > 1
										? grants.map((name) => ({
												value: name,
												label: name,
												icon: <RepositoryAvatar name={name} />,
											}))
										: []
								}
								repos={repos}
								onRepos={(next) =>
									setRepos(next.slice(0, 1 + MAX_EXTRA_REPOSITORIES))
								}
								maxRepos={1 + MAX_EXTRA_REPOSITORIES}
								onFiles={files.add}
							/>
							{project ? (
								<Chip label={project.name} onRemove={() => setProjectId('')} />
							) : null}
							<RepositoryBadge
								repositories={repos}
								onRemove={(name) => setRepos(repos.filter((r) => r !== name))}
							/>
							{agent?.model ? (
								<span className="truncate text-[13px] text-muted-foreground">
									{agent.model}
								</span>
							) : null}
							<span className="ml-auto flex items-center gap-2">
								<AgentMenu
									agents={agents}
									value={chosenId}
									onChange={(id) => {
										setPicked(id)
										setRepos([])
									}}
								/>
								<button
									type="submit"
									aria-label="Envoyer"
									disabled={!ready || create.isPending}
									className="grid size-8 cursor-pointer place-items-center rounded-full bg-primary text-primary-foreground transition-opacity hover:opacity-90 disabled:cursor-not-allowed disabled:opacity-40"
								>
									<ArrowUp aria-hidden="true" className="size-4" />
								</button>
							</span>
						</div>
						{create.isError ? (
							<p
								role="alert"
								className="m-0 mt-2 text-[13px] text-signal-danger"
							>
								{createError(create.error)}
							</p>
						) : null}
					</form>
				</div>
			</section>
			<aside aria-hidden="true" className="min-h-0 border-l bg-card">
				<div className="flex h-9 items-center border-b pl-3 text-[13px] font-semibold">
					Propriétés
				</div>
			</aside>
		</div>
	)
}
