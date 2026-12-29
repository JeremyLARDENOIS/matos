import { useNavigate } from '@tanstack/react-router'
import { useState } from 'react'
import { DialogTitle } from '#/components/ui/dialog'
import type { AgentFilter } from '#/domain/agent-team/agent-filters'
import { uniqueAgentId } from '#/domain/agent-team/agent-identity'
import { wizardFromTemplate } from '#/domain/agent-team/agent-template'
import { AgentsListDialog } from '#/domain/agent-team/feature/agents-list-dialog'
import { UnsavedChangesGuard } from '#/domain/agent-team/feature/unsaved-changes-guard'
import { harnessOfModel } from '#/domain/agent-team/harness'
import { useHarnesses } from '#/domain/agent-team/hooks/use-harnesses'
import {
	useAgentTemplates,
	useCreateTeamAgent,
	useTeamAgents,
	useUpdateTeamAgent,
} from '#/domain/agent-team/hooks/use-team-agents'
import {
	firstChoice,
	modelChoiceGroups,
} from '#/domain/agent-team/model-choice'
import { describeAgentError } from '#/domain/agent-team/team-agent'
import { WizardView } from '#/domain/agent-team/ui/wizard-view'
import {
	buildCreateRequest,
	buildWizardPatch,
	canAdvance,
	initialWizard,
	stepAfterName,
	stepBefore,
	type WizardState,
} from '#/domain/agent-team/wizard'
import { useMcpConnectors } from '#/domain/connectors/hooks/use-mcp-connectors'
import { useGithubRepositoryChoices } from '#/domain/integrations/hooks/use-github'
import { useModelInputs } from '#/domain/providers/hooks/use-model-inputs'
import { useProviderList } from '#/domain/providers/hooks/use-provider-list'
import { useSkills } from '#/domain/skills/hooks/use-skills'

interface Props {
	templateSlug?: string
	filter?: AgentFilter
}

export function AgentWizardDialog({ templateSlug, filter }: Props) {
	const [draft, setDraft] = useState<WizardState>(() =>
		initialWizard(templateSlug),
	)
	const team = useTeamAgents(false)
	const templates = useAgentTemplates()
	const skills = useSkills()
	const connectorsQuery = useMcpConnectors(false)
	const repositories = useGithubRepositoryChoices()
	const harnessesQuery = useHarnesses()
	const inputsOf = useModelInputs()
	const { providers, loading: providersLoading } = useProviderList()
	const create = useCreateTeamAgent()
	const configure = useUpdateTeamAgent()
	const navigate = useNavigate()

	const harnesses = harnessesQuery.data?.harnesses ?? []
	const state = {
		...draft,
		...(draft.model ? {} : firstChoice(harnesses, providers)),
	}
	const template = templates.data?.items.find((t) => t.slug === draft.template)
	const agents = team.data?.items ?? []
	const connectors = (connectorsQuery.data?.items ?? []).map((c) => ({
		slug: c.slug,
		name: c.name,
	}))
	const skillItems = skills.data?.items ?? []
	const busy = create.isPending || configure.isPending
	const ready =
		canAdvance(state) && (state.step !== 'template' || template !== undefined)

	const patch = (change: Partial<WizardState>) => {
		create.reset()
		setDraft((current) => ({ ...current, ...change }))
	}

	const submit = () => {
		if (busy || !ready) return
		const chosen =
			state.step === 'template' && template
				? wizardFromTemplate(
						template,
						state.name,
						skillItems.map((skill) => skill.slug),
					)
				: state
		create.mutate(
			{
				body: buildCreateRequest(
					chosen,
					uniqueAgentId(
						chosen.name,
						agents.map((a) => a.slug),
					),
					connectors.map((c) => c.slug),
				),
			},
			{
				onSuccess: (agent) =>
					configure.mutate(
						{
							path: { agent_id: agent.id },
							body: buildWizardPatch(
								chosen,
								agent,
								harnessOfModel(harnesses, chosen.model)?.name,
							),
						},
						{
							onSettled: () =>
								void navigate({
									to: '/agents/$agentId/{-$tab}',
									params: { agentId: agent.id },
									resetScroll: false,
									ignoreBlocker: true,
								}),
						},
					),
			},
		)
	}

	return (
		<AgentsListDialog
			filter={filter}
			locked={busy}
			className="sm:h-[min(760px,90dvh)] sm:max-w-[860px]"
		>
			{(close) => (
				<>
					<UnsavedChangesGuard
						active={draft.name.trim() !== ''}
						path="/agents/nouveau"
						title="Abandonner la création ?"
						description={`${draft.name.trim()} n'est pas encore créé, tes réponses seront perdues.`}
					/>
					<div className="flex h-12 shrink-0 items-center border-b border-rail-border pr-14 pl-5">
						<DialogTitle>Nouvel agent</DialogTitle>
					</div>
					<WizardView
						state={state}
						reportsOptions={agents.map((a) => ({ value: a.id, label: a.name }))}
						connectors={connectors}
						connectorsLoading={connectorsQuery.isPending}
						repositories={repositories}
						templates={templates.data?.items ?? []}
						templatesStatus={
							templates.isError
								? 'error'
								: templates.isPending || skills.isPending
									? 'pending'
									: 'success'
						}
						models={modelChoiceGroups(harnesses, providers)}
						inputsOf={inputsOf}
						modelsLoading={harnessesQuery.isPending || providersLoading}
						skills={skillItems.map((s) => ({ slug: s.slug, name: s.name }))}
						skillsLoading={skills.isPending}
						canAdvance={ready}
						busy={busy}
						onChange={patch}
						onBack={() => patch({ step: stepBefore(state.step) })}
						onNext={() => ready && patch({ step: stepAfterName(state) })}
						onCreate={submit}
						error={
							create.isError ? describeAgentError(create.error) : undefined
						}
						onCancel={close}
					/>
				</>
			)}
		</AgentsListDialog>
	)
}
