import type { Schemas } from '#/api/api.client'
import type { TeamAgent } from '#/domain/agent-team/team-agent'
import { initialWizard, type WizardState } from '#/domain/agent-team/wizard'

export type AgentTemplate = Schemas.TeamAgentTemplateResponse

export function wizardFromTemplate(
	template: AgentTemplate,
	name: string,
	skillCatalog: ReadonlyArray<string>,
): WizardState {
	return {
		...initialWizard(template.slug),
		step: 'template',
		name,
		role: template.role,
		title: template.description,
		model: template.suggested_model,
		instr: template.instructions,
		skills: template.skills.filter((skill) => skillCatalog.includes(skill)),
		hue: template.hue,
	}
}

export function hasUsableAgent(agents: ReadonlyArray<TeamAgent>): boolean {
	return agents.some(
		(agent) => !agent.generalist && !agent.archived && !agent.paused,
	)
}
