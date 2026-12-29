import type { Schemas } from '#/api/api.client'
import { buildDefaultConfig } from '#/domain/agent-team/agent-config'
import { hueOf } from '#/domain/agent-team/agent-identity'
import { DIRECTION } from '#/domain/agent-team/constants'
import { DEFAULT_ADAPTER } from '#/domain/agent-team/harness'
import { isValidModelId } from '#/domain/agent-team/model-id'
import type { TeamAgent } from '#/domain/agent-team/team-agent'

export type WizardStep = 'name' | 'start' | 'template' | 'config'

export interface WizardState {
	step: WizardStep
	name: string
	template: string
	role: string
	title: string
	reports: string
	model: string
	providerKey: string
	effort: string
	interval: string
	instr: string
	skills: ReadonlyArray<string>
	connectors: ReadonlyArray<string>
	repositories: ReadonlyArray<string>
	hue?: number
}

export function initialWizard(template = ''): WizardState {
	return {
		step: 'name',
		name: '',
		template,
		role: 'Général',
		title: '',
		reports: DIRECTION,
		model: '',
		providerKey: '',
		effort: 'Auto',
		interval: '1 h',
		instr: '',
		skills: [],
		connectors: [],
		repositories: [],
	}
}

export function canAdvance(w: WizardState): boolean {
	const named = w.name.trim().length > 0
	if (w.step === 'start') return false
	if (w.step === 'template') return named && w.template.length > 0
	if (w.step === 'config')
		return named && (w.model === '' || isValidModelId(w.model))
	return named
}

export function stepAfterName(w: WizardState): WizardStep {
	return w.template ? 'template' : 'start'
}

export function stepBefore(step: WizardStep): WizardStep {
	return step === 'template' || step === 'config' ? 'start' : 'name'
}

export function toggled<T>(list: ReadonlyArray<T>, item: T): T[] {
	return list.includes(item) ? list.filter((x) => x !== item) : [...list, item]
}

export function buildCreateRequest(
	w: WizardState,
	slug: string,
	grantable: ReadonlyArray<string>,
): Schemas.CreateTeamAgentRequest {
	const name = w.name.trim()
	const instructions = w.instr.trim()
	return {
		slug,
		name,
		role: w.role,
		description: w.title.trim(),
		model: w.model,
		hue: w.hue ?? hueOf(name),
		reports_to: w.reports === DIRECTION ? null : w.reports,
		connector_grants: w.connectors.filter((c) => grantable.includes(c)),
		...(w.repositories.length
			? { repository_grants: [...w.repositories] }
			: {}),
		...(instructions ? { instructions } : {}),
	}
}

export function buildWizardPatch(
	w: WizardState,
	agent: TeamAgent,
	adapterName: string = DEFAULT_ADAPTER,
): Schemas.UpdateTeamAgentRequest {
	return {
		config: {
			...agent.config,
			...buildDefaultConfig(agent, {
				title: w.title.trim() || w.role,
				adapter: adapterName,
				providerKey: w.providerKey,
				effort: w.effort,
				hb: w.interval !== 'Manuelle',
				interval: w.interval === 'Manuelle' ? '1 h' : w.interval,
			}),
		},
		skills: [...w.skills],
		change_summary: 'configuration initiale',
	}
}
