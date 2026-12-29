import { DIRECTION } from '#/domain/agent-team/constants'
import type { TeamAgent } from '#/domain/agent-team/team-agent'
import { RUNNER_KEY } from '#/domain/runners/runner-model'

export interface AgentForm {
	name: string
	description: string
	title: string
	role: string
	reports: string
	model: string
	providerKey: string
	fallbackProviderKey: string
	fallbackModel: string
	fallbackEffort: string
	effort: string
	adapter: string
	engine: string
	chrome: boolean
	skip: boolean
	turns: string
	hb: boolean
	interval: string
	instr: string
	gh: string
	trust: string
	autonomy: string
	pCreate: boolean
	pSkills: boolean
	pAssign: boolean
	webAccess: boolean
	canDeleg: boolean
	dScope: string
	dDepth: string
	dPar: string
	dBudget: string
	dReview: string
	dFail: string
	/** Le runner de l'agent ; vide : le seul runner en ligne. */
	runner: string
}

export type StoreField =
	'name' | 'description' | 'role' | 'model' | 'reports' | 'instr'
export type ConfigFields = Omit<AgentForm, StoreField | 'runner'>

export const FIELD_LABELS: Readonly<Record<keyof AgentForm, string>> = {
	name: 'nom',
	description: 'description',
	title: 'titre',
	role: 'rôle',
	reports: 'hiérarchie',
	model: 'modèle',
	providerKey: 'fournisseur',
	fallbackProviderKey: 'fournisseur de repli',
	fallbackModel: 'modèle de repli',
	fallbackEffort: 'effort du modèle de repli',
	effort: 'effort de réflexion',
	adapter: 'adaptateur',
	engine: 'moteur',
	chrome: 'Chrome',
	skip: 'permissions',
	turns: 'tours max',
	hb: 'cadence',
	interval: 'intervalle',
	instr: 'instructions',
	gh: 'identité GitHub',
	trust: 'profil de confiance',
	autonomy: 'autonomie',
	pCreate: 'droit de créer des agents',
	pSkills: "droit d'importer des skills",
	pAssign: "droit d'assigner",
	webAccess: 'accès web',
	canDeleg: 'droit de déléguer',
	dScope: 'périmètre de délégation',
	dDepth: 'profondeur de délégation',
	dPar: 'sous-tâches en parallèle',
	dBudget: 'budget par sous-tâche',
	dReview: 'relecture des résultats',
	dFail: 'gestion des échecs',
	runner: 'runner',
}

const FORM_KEYS = Object.keys(FIELD_LABELS) as ReadonlyArray<keyof AgentForm>

export const AUTONOMY_LEVELS: ReadonlyArray<{
	value: string
	label: string
	hint: string
}> = [
	{
		value: 'read_only',
		label: 'Lecture seule',
		hint: "L'agent lit et rapporte : aucune écriture, même validée.",
	},
	{
		value: 'ask',
		label: 'Sur validation',
		hint: "Chaque écriture attend l'approbation d'un humain.",
	},
	{
		value: 'auto',
		label: 'Autonome',
		hint: "L'agent écrit sans demander quand la tâche l'autorise.",
	},
]

export function diffForm(
	base: AgentForm,
	next: AgentForm,
): Array<keyof AgentForm> {
	return FORM_KEYS.filter(
		(key) => JSON.stringify(base[key]) !== JSON.stringify(next[key]),
	)
}

export function describeChanges(keys: ReadonlyArray<keyof AgentForm>): string {
	return keys.map((key) => FIELD_LABELS[key]).join(', ')
}

export function buildDefaultConfig(
	agent: Pick<TeamAgent, 'role' | 'model'>,
	overrides: Partial<ConfigFields> = {},
): ConfigFields {
	return {
		title: agent.role,
		providerKey: '',
		fallbackProviderKey: '',
		fallbackModel: '',
		fallbackEffort: 'Auto',
		effort: 'Auto',
		adapter: 'Claude Code',
		engine: 'ACP',
		chrome: false,
		skip: false,
		turns: '',
		hb: agent.model !== 'Aucun modèle',
		interval: '1 h',
		gh: 'person',
		trust: 'Collaboration normale',
		autonomy: 'auto',
		pCreate: false,
		pSkills: false,
		pAssign: true,
		webAccess: false,
		canDeleg: false,
		dScope: 'Équipe directe',
		dDepth: '2',
		dPar: '3',
		dBudget: '5 $',
		dReview: "L'agent parent",
		dFail: 'Réessayer 2 fois',
		...overrides,
	}
}

const CONFIG_KEYS = Object.keys(
	buildDefaultConfig({ role: '', model: '' }),
) as ReadonlyArray<keyof ConfigFields>

export function parseConfig(
	agent: Pick<TeamAgent, 'role' | 'model' | 'config'>,
): ConfigFields {
	const defaults = buildDefaultConfig(agent)
	const raw = agent.config ?? {}
	const parsed: Record<string, unknown> = { ...defaults }
	for (const key of CONFIG_KEYS) {
		const value = raw[key]
		if (typeof value === typeof defaults[key]) parsed[key] = value
	}
	return parsed as unknown as ConfigFields
}

export function configOf(form: AgentForm): ConfigFields {
	return Object.fromEntries(
		CONFIG_KEYS.map((key) => [key, form[key]]),
	) as unknown as ConfigFields
}

/** Le runner que nomme la configuration de l'agent ; vide sans réglage. */
export function runnerOf(agent: Pick<TeamAgent, 'config'>): string {
	const value = agent.config?.[RUNNER_KEY]
	return typeof value === 'string' ? value.trim() : ''
}

/**
 * La configuration à enregistrer : l'ancienne, les champs du formulaire, et
 * le runner, retiré pour « Automatique ».
 */
export function storedConfig(
	agent: Pick<TeamAgent, 'config'>,
	form: AgentForm,
): Record<string, unknown> {
	const config: Record<string, unknown> = {
		...agent.config,
		...configOf(form),
	}
	if (form.runner) config[RUNNER_KEY] = form.runner
	else delete config[RUNNER_KEY]
	return config
}

export function buildForm(agent: TeamAgent): AgentForm {
	return {
		...parseConfig(agent),
		runner: runnerOf(agent),
		name: agent.name,
		description: agent.description,
		role: agent.role,
		model: agent.model,
		instr: agent.instructions,
		reports: agent.reports_to ?? DIRECTION,
	}
}
