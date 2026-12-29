import { Link, useNavigate } from '@tanstack/react-router'
import { UserX } from 'lucide-react'
import { type ReactNode, useState } from 'react'
import type { Schemas } from '#/api/api.client'
import { EmptyState } from '#/components/layout/empty-state'
import { InlineAlert } from '#/components/layout/inline-alert'
import { Notice, useNotice } from '#/components/layout/notice'
import { Page } from '#/components/layout/page'
import { Button } from '#/components/ui/button'
import { Skeleton } from '#/components/ui/skeleton'
import {
	bundleFileName,
	bundleText,
	describeExportError,
} from '#/domain/agent-team/agent-bundle'
import {
	type AgentForm,
	buildForm,
	diffForm,
	FIELD_LABELS,
} from '#/domain/agent-team/agent-config'
import {
	describeMemoryError,
	withoutLine,
} from '#/domain/agent-team/agent-memory'
import {
	type AgentTabId,
	resolveAgentTab,
} from '#/domain/agent-team/agent-tabs'
import { AgentOverview } from '#/domain/agent-team/feature/agent-overview'
import { UnsavedChangesGuard } from '#/domain/agent-team/feature/unsaved-changes-guard'
import { adapterNameOf } from '#/domain/agent-team/harness'
import {
	useDefaultAgent,
	useSetDefaultAgent,
} from '#/domain/agent-team/hooks/use-default-agent'
import { useHarnesses } from '#/domain/agent-team/hooks/use-harnesses'
import {
	useActiveRuns,
	useAgentCards,
	useExportTeamAgent,
	useReplaceTeamAgentMemory,
	useRestoreTeamAgentRevision,
	useTeamAgent,
	useTeamAgentIdentity,
	useTeamAgentMemory,
	useTeamAgentRevisions,
	useTeamAgents,
	useUpdateTeamAgent,
} from '#/domain/agent-team/hooks/use-team-agents'
import { lacksProvider } from '#/domain/agent-team/model-choice'
import { isValidModelId, MODEL_ID_ERROR } from '#/domain/agent-team/model-id'
import { ancestorsOf, subAgents } from '#/domain/agent-team/org-tree'
import { agentPatch } from '#/domain/agent-team/save-agent'
import {
	describeAgentError,
	type TeamAgent,
} from '#/domain/agent-team/team-agent'
import { AgentHeader } from '#/domain/agent-team/ui/agent-header'
import { AgentTabBar } from '#/domain/agent-team/ui/agent-tab-bar'
import { ConnectorsTab } from '#/domain/agent-team/ui/connectors-tab'
import {
	type DelegatedTask,
	DelegationTab,
} from '#/domain/agent-team/ui/delegation-tab'
import {
	type InstructionsMode,
	InstructionsTab,
} from '#/domain/agent-team/ui/instructions-tab'
import { MemoryTab } from '#/domain/agent-team/ui/memory-tab'
import { PermsTab } from '#/domain/agent-team/ui/perms-tab'
import { RevisionsTab } from '#/domain/agent-team/ui/revisions-tab'
import { RuntimeTab } from '#/domain/agent-team/ui/runtime-tab'
import { SaveBar } from '#/domain/agent-team/ui/save-bar'
import { SkillsTab } from '#/domain/agent-team/ui/skills-tab'
import { SourcesTab } from '#/domain/agent-team/ui/sources-tab'
import { useMcpConnectors } from '#/domain/connectors/hooks/use-mcp-connectors'
import { useIsAdmin } from '#/domain/identity/hooks/use-is-admin'
import { useGithubRepositoryChoices } from '#/domain/integrations/hooks/use-github'
import { useModelInputs } from '#/domain/providers/hooks/use-model-inputs'
import { useProviderList } from '#/domain/providers/hooks/use-provider-list'
import { useRunners } from '#/domain/runners/hooks/use-runners'
import { runnerOptions } from '#/domain/runners/runner-model'
import { useSkills } from '#/domain/skills/hooks/use-skills'
import { useCards } from '#/domain/tasks/hooks/use-tasks'
import { type Task, toTask } from '#/domain/tasks/model'
import { shortName } from '#/lib/agent-name'
import { downloadText } from '#/lib/download-text'
import { cn } from '#/lib/utils'

interface Props {
	agentId: string
	tab?: string
	mode?: InstructionsMode
}

interface BodyProps {
	agent: TeamAgent
	agents: ReadonlyArray<TeamAgent>
	tab: AgentTabId
	mode: InstructionsMode
}

const CLOSED = new Set(['done', 'cancelled'])
const SAVE_TABS: ReadonlyArray<AgentTabId> = [
	'instructions',
	'team',
	'connectors',
	'runtime',
	'perms',
]
const RECENT = 6
const SHELL = 'pt-4 sm:pt-4 md:pt-4 pb-12 text-[13.5px] leading-normal'

const byRecent = (a: Task, b: Task) =>
	Date.parse(b.card.updated_at) - Date.parse(a.card.updated_at)

function AgentDetailBody({ agent, agents, tab, mode }: BodyProps) {
	const isAdmin = useIsAdmin()
	const update = useUpdateTeamAgent()
	const restore = useRestoreTeamAgentRevision()
	const exportAgent = useExportTeamAgent()
	const revisions = useTeamAgentRevisions(agent.id, tab === 'rev')
	const memory = useTeamAgentMemory(agent.id, tab === 'memory')
	const replaceMemory = useReplaceTeamAgentMemory()
	const agentCards = useAgentCards(agent.id)
	const allCards = useCards()
	const activeRuns = useActiveRuns()
	const identity = useTeamAgentIdentity(agent.id)
	const harnesses = useHarnesses().data?.harnesses ?? []
	const inputsOf = useModelInputs()
	const providerList = useProviderList()
	const missing = lacksProvider(agent, providerList.providers)
	const [draft, setDraft] = useState<AgentForm | null>(null)
	const navigate = useNavigate()
	const defaultAgent = useDefaultAgent()
	const setDefaultAgent = useSetDefaultAgent()
	const [message, setMessage] = useNotice()
	const connectors = useMcpConnectors(false)
	const repositories = useGithubRepositoryChoices(tab === 'connectors')
	const runners = useRunners(tab === 'runtime')
	const skills = useSkills(false, tab === 'skills')
	const [skillsDraft, setSkillsDraft] = useState<ReadonlyArray<string> | null>(
		null,
	)

	const [memoryDraft, setMemoryDraft] = useState<string | null>(null)

	const base = buildForm(agent)
	const form = draft ?? base
	const dirty = diffForm(base, form).length > 0
	const patch = (change: Partial<AgentForm>) => setDraft({ ...form, ...change })
	const short = shortName(agent.name)
	const adapter = adapterNameOf(harnesses, form.model, form.adapter)

	const pool = agents.some((a) => a.id === agent.id)
		? agents
		: [agent, ...agents]
	const subs = subAgents(pool, agent.id)
	const ancestors = ancestorsOf(pool, agent.id)
	const parent = pool.find((a) => a.id === agent.reports_to)
	const granted = agent.connector_grants

	const now = Date.now()
	const ownTasks = (agentCards.data?.items ?? [])
		.map((card) => toTask(card, now))
		.sort(byRecent)
	const ownIds = new Set(ownTasks.map((t) => t.id))
	const allTasks = (allCards.data?.items ?? []).map((card) => toTask(card, now))
	const runs = (activeRuns.data?.items ?? []).filter(
		(r) => r.run.card_id && ownIds.has(r.run.card_id),
	)

	const send = (
		body: Schemas.UpdateTeamAgentRequest,
		target: string,
		success: string,
	) =>
		update.mutate(
			{ path: { agent_id: target }, body },
			{
				onSuccess: () => setMessage(success),
				onError: (error) => setMessage(describeAgentError(error)),
			},
		)

	const save = () => {
		if (form.model !== base.model && !isValidModelId(form.model)) {
			setMessage(MODEL_ID_ERROR)
			return
		}
		const body = agentPatch(agent, base, form)
		if (Object.keys(body).length === 0) {
			setDraft(null)
			return
		}
		update.mutate(
			{ path: { agent_id: agent.id }, body },
			{
				onSuccess: (saved) => {
					setDraft(null)
					setMessage(`Enregistré · révision ${saved.revision} créée`)
				},
				onError: (error) => setMessage(describeAgentError(error)),
			},
		)
	}

	const toggleConnector = (slug: string, allowed: boolean) => {
		if (!allowed) {
			send(
				{
					connector_grants: granted.filter((c) => c !== slug),
					change_summary: 'connecteurs',
				},
				agent.id,
				`Accès retiré à ${short}`,
			)
			return
		}
		if (granted.includes(slug)) return
		const label =
			connectors.data?.items.find((c) => c.slug === slug)?.name ?? slug
		send(
			{ connector_grants: [...granted, slug], change_summary: 'connecteurs' },
			agent.id,
			`${short} peut utiliser ${label}`,
		)
	}

	const repositoryGrants = agent.repository_grants
	const addRepository = (repository: string) => {
		if (repositoryGrants.includes(repository)) return
		send(
			{
				repository_grants: [...repositoryGrants, repository],
				change_summary: 'dépôts GitHub',
			},
			agent.id,
			`${short} peut travailler sur ${repository}`,
		)
	}
	const removeRepository = (repository: string) =>
		send(
			{
				repository_grants: repositoryGrants.filter((r) => r !== repository),
				change_summary: 'dépôts GitHub',
			},
			agent.id,
			`Accès à ${repository} retiré à ${short}`,
		)

	const selectedSkills = skillsDraft ?? agent.skills
	const skillsDirty =
		selectedSkills.length !== agent.skills.length ||
		selectedSkills.some((skill) => !agent.skills.includes(skill))
	const memoryDirty =
		memoryDraft !== null && memoryDraft !== (memory.data?.content ?? '')
	const saveSkills = () =>
		update.mutate(
			{
				path: { agent_id: agent.id },
				body: { skills: [...selectedSkills], change_summary: 'compétences' },
			},
			{
				onSuccess: () => {
					setSkillsDraft(null)
					setMessage('Compétences enregistrées')
				},
				onError: (error) => setMessage(describeAgentError(error)),
			},
		)

	const rename = (name: string) =>
		update.mutate(
			{
				path: { agent_id: agent.id },
				body: { name, change_summary: FIELD_LABELS.name },
			},
			{
				onSuccess: (saved) => {
					setDraft(
						(current) =>
							current && {
								...current,
								name: current.name === base.name ? saved.name : current.name,
							},
					)
					setMessage(`Agent renommé en « ${saved.name} »`)
				},
				onError: (error) => setMessage(describeAgentError(error)),
			},
		)

	const toggleArchive = () =>
		send(
			{
				archived: !agent.archived,
				change_summary: agent.archived ? 'restauration' : 'archivage',
			},
			agent.id,
			agent.archived ? `${short} restauré` : `${short} archivé`,
		)

	const exportToFile = () =>
		exportAgent.mutate(agent.id, {
			onSuccess: (bundle) => {
				downloadText(
					bundleText(bundle),
					bundleFileName(bundle),
					'application/json',
				)
				setMessage(`${short} exporté, sans clé, mémoire ni historique`)
			},
			onError: (error) => setMessage(describeExportError(error)),
		})

	const resume = () =>
		send(
			{ paused: false, change_summary: 'reprise' },
			agent.id,
			'Agent relancé',
		)

	const removeSub = (subId: string) =>
		send(
			{ reports_to: parent?.id ?? null, change_summary: 'hiérarchie' },
			subId,
			'Sous-agent rattaché au parent de cet agent',
		)

	const restoreRevision = (revision: number) =>
		restore.mutate(
			{ path: { agent_id: agent.id, revision } },
			{
				onSuccess: (restored) => {
					setDraft(null)
					setMessage(
						`Révision ${revision} restaurée (révision ${restored.revision} créée)`,
					)
				},
				onError: (error) => setMessage(describeAgentError(error)),
			},
		)

	const saveMemory = (content: string, success: string, onSaved?: () => void) =>
		replaceMemory.mutate(
			{ path: { agent_id: agent.id }, body: { content } },
			{
				onSuccess: () => {
					onSaved?.()
					setMessage(success)
				},
				onError: (error) => setMessage(describeMemoryError(error)),
			},
		)

	const assign = (agentId: string) =>
		void navigate({ to: '/tasks/nouvelle', search: { agent: agentId } })

	const toggleDefault = () => {
		const makeDefault = defaultAgent.data?.agent_id !== agent.id
		setDefaultAgent.mutate(
			{ body: { agent_id: makeDefault ? agent.id : null } },
			{
				onSuccess: () =>
					setMessage(
						makeDefault
							? `${agent.name} démarre désormais les nouvelles tâches`
							: 'Plus d’agent par défaut',
					),
				onError: (error) => setMessage(describeAgentError(error)),
			},
		)
	}

	const taskById = new Map(allTasks.map((t) => [t.id, t]))
	const recent: DelegatedTask[] = allTasks
		.filter((t) => t.parentId && taskById.get(t.parentId)?.agentId === agent.id)
		.sort(byRecent)
		.slice(0, RECENT)
		.map((task) => ({
			task,
			assignee: pool.find((a) => a.id === task.agentId),
		}))

	const others = pool
		.filter((a) => a.id !== agent.id)
		.map((a) => ({ value: a.id, label: a.name }))

	const openTasks = (id: string) =>
		allTasks.filter((t) => t.agentId === id && !CLOSED.has(t.status)).length

	const headed = tab === 'overview'
	const showBar =
		dirty &&
		SAVE_TABS.includes(tab) &&
		(tab !== 'instructions' || mode === 'editer')

	return (
		<Page className={SHELL}>
			<UnsavedChangesGuard
				active={dirty || skillsDirty || memoryDirty}
				path={`/agents/${agent.id}`}
				title="Abandonner les modifications ?"
				description={`Ce que tu as changé sur ${agent.name} n'est pas enregistré et sera perdu.`}
			/>
			{headed ? (
				<AgentHeader
					agent={agent}
					missingProvider={missing}
					title={form.title}
					paused={agent.paused}
					mood={
						agent.paused
							? 'sleep'
							: runs.length > 0 || agent.status === 'running'
								? 'running'
								: 'idle'
					}
					busy={update.isPending}
					isDefault={defaultAgent.data?.agent_id === agent.id}
					onToggleDefault={toggleDefault}
					onRename={rename}
					onResume={resume}
					onExport={exportToFile}
					onToggleArchive={toggleArchive}
				/>
			) : null}
			<AgentTabBar agentId={agent.id} active={tab} />
			<Notice message={message} />
			<div
				className={cn('mt-4 flex min-w-0 flex-col gap-5', !headed && 'lg:mt-0')}
			>
				{tab === 'overview' ? (
					<AgentOverview
						agent={agent}
						form={base}
						adapter={adapter}
						harnesses={harnesses}
						providers={providerList}
						parent={parent}
						subs={subs}
						tasks={ownTasks.slice(0, RECENT)}
						taskCount={ownTasks.length}
						tasksLoading={agentCards.isPending}
						tasksError={agentCards.isError}
						activeRun={runs[0]}
						identity={{
							identity: identity.data,
							loading: identity.isPending,
							error: identity.isError,
						}}
						resuming={update.isPending}
						onResume={resume}
					/>
				) : null}
				{tab === 'instructions' ? (
					<InstructionsTab
						agentId={agent.id}
						mode={mode}
						instr={form.instr}
						onChange={(instr) => patch({ instr })}
					/>
				) : null}
				{tab === 'memory' ? (
					<MemoryTab
						memory={memory.data}
						loading={memory.isPending}
						error={memory.isError}
						saving={replaceMemory.isPending}
						draft={memoryDraft}
						onDraftChange={setMemoryDraft}
						onRemoveLine={(index) =>
							saveMemory(
								withoutLine(memory.data?.content ?? '', index),
								'Ligne supprimée',
							)
						}
						onSave={(content) =>
							saveMemory(content, 'Mémoire enregistrée', () =>
								setMemoryDraft(null),
							)
						}
					/>
				) : null}
				{tab === 'skills' ? (
					<SkillsTab
						active={agent.skills}
						selected={selectedSkills}
						catalog={skills.data?.items ?? []}
						loading={skills.isPending}
						error={skills.isError}
						busy={update.isPending}
						onChange={setSkillsDraft}
						onRetry={() => void skills.refetch()}
					/>
				) : null}
				{tab === 'sources' ? <SourcesTab agentId={agent.id} /> : null}
				{tab === 'team' ? (
					<DelegationTab
						agent={agent}
						ancestors={ancestors}
						subs={subs.map((sub) => ({
							agent: sub,
							openTasks: openTasks(sub.id),
						}))}
						candidates={pool.filter(
							(a) =>
								a.id !== agent.id &&
								!subs.some((sub) => sub.id === a.id) &&
								!ancestors.some((anc) => anc.id === a.id),
						)}
						recent={recent}
						form={form}
						onChange={patch}
						onRemove={removeSub}
						onAssign={(sub) => assign(sub.id)}
						onAdd={(id) =>
							send(
								{ reports_to: agent.id, change_summary: 'hiérarchie' },
								id,
								'Sous-agent ajouté',
							)
						}
					/>
				) : null}
				{tab === 'connectors' ? (
					<ConnectorsTab
						connectors={connectors.data?.items ?? []}
						loading={connectors.isPending}
						error={connectors.isError}
						granted={granted}
						form={form}
						onToggle={toggleConnector}
						onChange={patch}
						repositories={repositories}
						repositoryGrants={repositoryGrants}
						busy={update.isPending}
						onAddRepository={addRepository}
						onRemoveRepository={removeRepository}
					/>
				) : null}
				{tab === 'runtime' ? (
					<RuntimeTab
						form={form}
						harnesses={harnesses}
						providers={providerList}
						inputsOf={inputsOf}
						missingProvider={lacksProvider(
							{
								archived: agent.archived,
								config: {
									providerKey: form.providerKey,
									fallbackProviderKey: form.fallbackProviderKey,
								},
							},
							providerList.providers,
						)}
						reportsOptions={others}
						runnerOptions={runnerOptions(
							runners.data?.items ?? [],
							form.runner,
						)}
						onChange={patch}
					/>
				) : null}
				{tab === 'perms' ? (
					<PermsTab form={form} onChange={patch} canSetAutonomy={isAdmin} />
				) : null}
				{tab === 'rev' ? (
					<RevisionsTab
						current={agent.revision}
						revisions={revisions.data?.items ?? []}
						loading={revisions.isPending}
						error={revisions.isError}
						restoring={restore.isPending}
						onRestore={restoreRevision}
					/>
				) : null}
			</div>

			{tab === 'skills' && skillsDirty ? (
				<SaveBar
					busy={update.isPending}
					onCancel={() => setSkillsDraft(null)}
					onSave={saveSkills}
				/>
			) : null}
			{showBar ? (
				<SaveBar
					busy={update.isPending}
					onCancel={() => setDraft(null)}
					onSave={save}
				/>
			) : null}
		</Page>
	)
}

function Placeholder({ children }: { children: ReactNode }) {
	return <Page className={SHELL}>{children}</Page>
}

export function AgentDetailPage({ agentId, tab, mode = 'lire' }: Props) {
	const query = useTeamAgent(agentId)
	const team = useTeamAgents(false)
	if (query.isPending) {
		return (
			<Placeholder>
				<output className="grid gap-2.5">
					<span className="sr-only">Chargement…</span>
					<Skeleton className="h-10 w-72" />
					<Skeleton className="h-48 rounded-lg" />
				</output>
			</Placeholder>
		)
	}
	if (query.isError || !query.data) {
		const notFound = (query.error as { status?: number } | null)?.status === 404
		if (notFound) {
			return (
				<Placeholder>
					<EmptyState
						icon={UserX}
						title="Agent introuvable"
						description="Cet agent n'existe pas ou n'appartient pas à cette organisation."
						action={
							<Button asChild variant="outline">
								<Link to="/agents">Retour à l'équipe</Link>
							</Button>
						}
					/>
				</Placeholder>
			)
		}
		return (
			<Placeholder>
				<InlineAlert tone="danger">Impossible de charger l'agent.</InlineAlert>
			</Placeholder>
		)
	}
	return (
		<AgentDetailBody
			key={query.data.id}
			agent={query.data}
			agents={team.data?.items ?? []}
			tab={resolveAgentTab(tab)}
			mode={mode}
		/>
	)
}
