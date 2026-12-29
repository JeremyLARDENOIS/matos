import type { Schemas } from '#/api/api.client'
import {
	kindSource,
	type ModelChoice,
	type ModelChoiceGroup,
	type ModelSource,
	NO_CHOICE,
	providerSource,
} from '#/domain/agent-team/model-choice'
import type { Provider, ProviderKind } from '#/domain/providers/model'
import type { ModelInput } from '#/domain/providers/model-inputs'

export type Assignments = Schemas.ModelAssignmentsDto
export type RoleKey = Exclude<keyof Assignments, 'fallbacks'>
type Capability = 'chat' | 'embeddings' | 'transcription' | 'ocr'

export interface RoleSpec {
	key: RoleKey
	label: string
	description: string
	/** `harness` : l'Exécutant tourne dans un harnais de code, pas chez un fournisseur. */
	capability: Capability | 'harness'
	/** Sans choix, le rôle prend ce repli ; `null` : il reste sans modèle. Absent : choix obligatoire. */
	unset?: string
	/** Ce que l'étape reçoit, quand ce n'est pas du texte. */
	input?: ModelInput
}

export const ROLE_SPECS: ReadonlyArray<RoleSpec> = [
	{
		key: 'captain',
		label: 'Capitaine',
		description:
			'Répond dans les conversations. Ex. : « Où en est ce projet ? »',
		capability: 'chat',
		unset: 'Comme le Rédacteur',
	},
	{
		key: 'extractor',
		label: 'Extracteur',
		description:
			"Repère les actions d'un compte rendu. Ex. : « Paul envoie le devis ».",
		capability: 'chat',
	},
	{
		key: 'writer',
		label: 'Rédacteur',
		description:
			'Rédige les tâches proposées. Ex. : un titre et une description.',
		capability: 'chat',
	},
	{
		key: 'judge',
		label: 'Juge',
		description: 'Écarte les doublons. Ex. : une tâche déjà au tableau.',
		capability: 'chat',
	},
	{
		key: 'router',
		label: 'Routeur',
		description:
			'Choisit à qui confier une tâche. Ex. : une faille va à Sécurité.',
		capability: 'chat',
		unset: 'Aucun : le Généraliste reçoit les tâches',
	},
	{
		key: 'integrator',
		label: 'Intégrateur',
		description: 'Agit dans les outils connectés. Ex. : commenter un ticket.',
		capability: 'chat',
		unset: 'Comme le Rédacteur',
	},
	{
		key: 'executor',
		label: 'Exécutant',
		description: "Modifie le code d'un dépôt. Ex. : ouvrir une pull request.",
		capability: 'harness',
		unset: 'Modèle par défaut du harnais',
	},
	{
		key: 'reader',
		label: 'Lecteur',
		description:
			"Extrait le texte d'un PDF, déposé ou joint à une tâche ou à une conversation. Mistral seulement. Ex. : un devis.",
		capability: 'ocr',
		unset: 'Aucun',
		input: 'pdf',
	},
	{
		key: 'transcriber',
		label: 'Transcripteur',
		description:
			'Transcrit un enregistrement, déposé ou joint à une tâche ou à une conversation. Ex. : une réunion.',
		capability: 'transcription',
		unset: 'Aucun',
		input: 'audio',
	},
	{
		key: 'embeddings',
		label: 'Recherche',
		description:
			'Retrouve ce qui ressemble à une demande. Ex. : les tâches proches.',
		capability: 'embeddings',
	},
]

export const ROLE_GROUPS: ReadonlyArray<{
	id: string
	title: string
	roles: ReadonlyArray<RoleKey>
}> = [
	{
		id: 'steps-meeting',
		title: 'De la réunion à la tâche',
		roles: ['transcriber', 'reader', 'extractor', 'judge', 'writer'],
	},
	{
		id: 'steps-run',
		title: 'Exécution des tâches',
		roles: ['router', 'integrator', 'executor'],
	},
	{
		id: 'steps-chat',
		title: 'Conversations et recherche',
		roles: ['captain', 'embeddings'],
	},
]

export type RoleDraft = Readonly<Record<RoleKey, string>>

export const FALLBACK_ROLES = [
	'captain',
	'extractor',
	'writer',
	'judge',
	'integrator',
] as const satisfies ReadonlyArray<RoleKey>

export type FallbackRole = (typeof FALLBACK_ROLES)[number]
export type FallbackDraft = Readonly<
	Partial<Record<FallbackRole, ReadonlyArray<string>>>
>

export function isFallbackRole(key: RoleKey): key is FallbackRole {
	return (FALLBACK_ROLES as ReadonlyArray<string>).includes(key)
}

export function fallbackDraftOf(
	assignments: Assignments | null | undefined,
): FallbackDraft {
	const draft: Partial<Record<FallbackRole, ReadonlyArray<string>>> = {}
	for (const role of FALLBACK_ROLES) {
		const chain = assignments?.fallbacks?.[role]
		if (chain?.length) draft[role] = chain.map(encodeRef)
	}
	return draft
}

export function firstFallback(draft: FallbackDraft, role: FallbackRole) {
	return draft[role]?.[0] ?? ''
}

/** Remplace le premier repli du rôle, sans toucher à la suite de la chaîne ; vide : le retire. */
export function withFirstFallback(
	draft: FallbackDraft,
	role: FallbackRole,
	value: string,
): FallbackDraft {
	const tail = (draft[role] ?? []).slice(1)
	const chain = value ? [value, ...tail] : tail
	return { ...draft, [role]: chain }
}

export function sameFallbacks(a: FallbackDraft, b: FallbackDraft): boolean {
	return FALLBACK_ROLES.every(
		(role) => (a[role] ?? []).join(',') === (b[role] ?? []).join(','),
	)
}

export function fallbacksOf(
	draft: FallbackDraft,
): Record<string, Schemas.ModelRefDto[]> {
	const chains: Record<string, Schemas.ModelRefDto[]> = {}
	for (const role of FALLBACK_ROLES) {
		const chain = (draft[role] ?? []).flatMap((value) => {
			const ref = decodeRef(value)
			return ref ? [ref] : []
		})
		if (chain.length) chains[role] = chain
	}
	return chains
}

const SEPARATOR = '|'
const ACCOUNT = '@'

export function encodeRef(ref: Schemas.ModelRefDto): string {
	const account = ref.key_id ? `${ACCOUNT}${ref.key_id}` : ''
	return `${ref.provider}${account}${SEPARATOR}${ref.model}`
}

export function decodeRef(value: string): Schemas.ModelRefDto | null {
	const at = value.indexOf(SEPARATOR)
	if (at <= 0) return null
	const [provider, account] = value.slice(0, at).split(ACCOUNT)
	return {
		provider: provider as ProviderKind,
		model: value.slice(at + 1),
		...(account ? { key_id: account } : {}),
	}
}

export function draftOf(
	assignments: Assignments | null | undefined,
): RoleDraft {
	const draft = {} as Record<RoleKey, string>
	for (const { key } of ROLE_SPECS) {
		const value = assignments?.[key]
		draft[key] =
			value == null ? '' : typeof value === 'string' ? value : encodeRef(value)
	}
	return draft
}

type CatalogModel = Schemas.ModelResponse

const LIGHT_ROLES = [
	'judge',
	'router',
] as const satisfies ReadonlyArray<RoleKey>
const STANDARD_ROLES = [
	'extractor',
	'writer',
] as const satisfies ReadonlyArray<RoleKey>

function costOf(model: CatalogModel): number | null {
	const input = model.price?.input_per_mtok_micros
	const output = model.price?.output_per_mtok_micros
	return input == null || output == null ? null : input + output
}

function byCost(models: ReadonlyArray<CatalogModel>): CatalogModel[] {
	return models
		.filter((model) => costOf(model) !== null)
		.sort((a, b) => (costOf(a) ?? 0) - (costOf(b) ?? 0))
}

function refOf(model: CatalogModel | undefined): string | undefined {
	return model && encodeRef({ provider: model.provider, model: model.id })
}

/**
 * Un modèle par rôle, choisi sur les prix du catalogue du fournisseur cloud le mieux fourni :
 * le moins cher pour les vérifications courtes, le prix médian pour la lecture et l'écriture,
 * jamais le plus cher par défaut.
 */
export function suggestedDraft(
	models: ReadonlyArray<CatalogModel>,
): Partial<RoleDraft> {
	const chatByProvider = new Map<ProviderKind, CatalogModel[]>()
	for (const model of byCost(models)) {
		if (!model.capabilities.chat || model.provider === 'openai_compatible')
			continue
		chatByProvider.set(model.provider, [
			...(chatByProvider.get(model.provider) ?? []),
			model,
		])
	}
	const [provider, chat] = [...chatByProvider].reduce<
		[ProviderKind | null, CatalogModel[]]
	>(
		(best, entry) => (entry[1].length > best[1].length ? entry : best),
		[null, []],
	)
	const draft: Partial<Record<RoleKey, string>> = {}
	if (chat.length) {
		const cheapest = refOf(chat[0])
		const median = refOf(chat[Math.floor((chat.length - 1) / 2)])
		for (const role of LIGHT_ROLES) draft[role] = cheapest
		for (const role of STANDARD_ROLES) draft[role] = median
	}
	const preferred = (capable: (model: CatalogModel) => boolean) => {
		const candidates = models.filter(capable)
		const priced = byCost(candidates)
		const own = (list: CatalogModel[]) =>
			list.find((model) => model.provider === provider)
		return refOf(own(priced) ?? priced[0] ?? own(candidates) ?? candidates[0])
	}
	draft.embeddings = preferred(
		(model) =>
			model.capabilities.embeddings && model.provider !== 'openai_compatible',
	)
	draft.transcriber = preferred(
		(model) =>
			model.capabilities.transcription && model.provider !== 'anthropic',
	)
	draft.reader = preferred(
		(model) => model.capabilities.ocr && model.provider === 'mistral',
	)
	return Object.fromEntries(
		Object.entries(draft).filter(([, value]) => value),
	) as Partial<RoleDraft>
}

/** Les suggestions, pour les seuls rôles encore sans modèle. */
export function prefillOf(
	saved: RoleDraft,
	suggested: Partial<RoleDraft>,
): Partial<RoleDraft> {
	const prefill: Partial<Record<RoleKey, string>> = {}
	for (const { key } of ROLE_SPECS) {
		const value = suggested[key]
		if (!saved[key] && value) prefill[key] = value
	}
	return prefill
}

/** Rôles obligatoires encore sans modèle. */
export function missingRoles(draft: RoleDraft): RoleSpec[] {
	return ROLE_SPECS.filter(
		(spec) => spec.unset === undefined && !draft[spec.key],
	)
}

export function assignmentsOf(
	draft: RoleDraft,
	fallbacks?: FallbackDraft,
): Assignments | null {
	const ref = (key: RoleKey) => decodeRef(draft[key])
	const extractor = ref('extractor')
	const judge = ref('judge')
	const writer = ref('writer')
	const embeddings = ref('embeddings')
	if (!extractor || !judge || !writer || !embeddings) return null
	return {
		extractor,
		judge,
		writer,
		embeddings,
		captain: ref('captain'),
		integrator: ref('integrator'),
		router: ref('router'),
		reader: ref('reader'),
		transcriber: ref('transcriber'),
		...(draft.executor ? { executor: draft.executor } : {}),
		...(fallbacks ? { fallbacks: fallbacksOf(fallbacks) } : {}),
	}
}

export const SILENT_ACCOUNT = 'Ce compte ne répond pas : teste sa clé.'

const accountKey = ({ kind, id }: Provider) => `${kind}${ACCOUNT}${id}`

function serves({ key }: RoleSpec, kind: ProviderKind): boolean {
	if (key === 'reader') return kind === 'mistral'
	if (key === 'transcriber' || key === 'embeddings') return kind !== 'anthropic'
	return true
}

/** Comptes que l'étape peut appeler : actifs, avec une clé API, et partagés pour la Recherche. */
export function accountsFor(
	spec: RoleSpec,
	providers: ReadonlyArray<Provider>,
): ReadonlyArray<Provider> {
	return providers.filter(
		({ enabled, type, kind, scope }) =>
			enabled &&
			type !== 'claude_code' &&
			serves(spec, kind) &&
			(spec.key !== 'embeddings' || scope === 'organization'),
	)
}

/** Modèles du catalogue qui savent tenir le rôle, groupés par compte. */
export function catalogGroups(
	spec: RoleSpec,
	models: ReadonlyArray<Schemas.ModelResponse>,
	accounts: ReadonlyArray<Provider>,
	silent: ReadonlyArray<string> = [],
): ModelChoiceGroup[] {
	const { capability } = spec
	if (capability === 'harness') return []
	const capable = models.filter(
		(model) => model.capabilities[capability] && serves(spec, model.provider),
	)
	const groups: ModelChoiceGroup[] = accounts.map((account) => ({
		...providerSource(account),
		providerKey: accountKey(account),
		models: capable
			.filter(({ key_ids }) => key_ids.includes(account.id))
			.map((model) => model.id),
		...(silent.includes(account.id) ? { problem: SILENT_ACCOUNT } : {}),
	}))
	const keyless = capable.filter(({ key_ids }) => key_ids.length === 0)
	for (const kind of new Set(keyless.map((model) => model.provider))) {
		groups.push({
			...kindSource(kind, []),
			providerKey: kind,
			models: keyless
				.filter((model) => model.provider === kind)
				.map((model) => model.id),
		})
	}
	return groups.filter((group) => group.models.length > 0 || group.problem)
}

export function harnessGroups(
	harnesses: ReadonlyArray<Schemas.HarnessResponse>,
	source: (kind: ProviderKind, name: string) => ModelSource,
	usable: (kind: ProviderKind) => boolean,
): ModelChoiceGroup[] {
	return harnesses
		.filter((harness) => usable(harness.provider))
		.map((harness) => ({
			...source(harness.provider, harness.name),
			providerKey: harness.id,
			models: harness.models,
		}))
}

export function choiceOf(value: string): ModelChoice {
	const at = value.indexOf(SEPARATOR)
	return at > 0
		? { model: value.slice(at + 1), providerKey: value.slice(0, at) }
		: NO_CHOICE
}

export function refValue({ model, providerKey }: ModelChoice): string {
	return model ? `${providerKey}${SEPARATOR}${model}` : ''
}

export interface AccountChoice {
	choice: ModelChoice
	account?: Provider
	/** Le compte retenu n'existe plus, est désactivé, ou appartient à quelqu'un d'autre. */
	gone: boolean
	/** Comptes possibles quand le choix n'en retient aucun. */
	candidates: number
}

/** Le compte d'un choix. Un choix sans compte prend le seul compte possible, s'il n'y en a qu'un. */
export function accountChoice(
	value: string,
	accounts: ReadonlyArray<Provider>,
): AccountChoice {
	const ref = decodeRef(value)
	const choice = choiceOf(value)
	if (!ref) return { choice, gone: false, candidates: 0 }
	if (ref.key_id) {
		const account = accounts.find(({ id }) => id === ref.key_id)
		return { choice, account, gone: !account, candidates: 0 }
	}
	const own = accounts.filter(({ kind }) => kind === ref.provider)
	const [only] = own
	return only && own.length === 1
		? {
				choice: { ...choice, providerKey: accountKey(only) },
				account: only,
				gone: false,
				candidates: 1,
			}
		: { choice, gone: false, candidates: own.length }
}

/** Ajoute le modèle choisi s'il manque aux groupes, pour ne jamais l'effacer en silence. */
export function withCurrent(
	groups: ReadonlyArray<ModelChoiceGroup>,
	{ model, providerKey }: ModelChoice,
	source: ModelSource | undefined,
): ReadonlyArray<ModelChoiceGroup> {
	const own = groups.find((group) => group.providerKey === providerKey)
	if (!model || own?.models.includes(model)) return groups
	if (own)
		return groups.map((group) =>
			group === own ? { ...own, models: [model, ...own.models] } : group,
		)
	return source
		? [{ ...source, providerKey, models: [model] }, ...groups]
		: groups
}

export function describeAssignmentsError(error: unknown): string {
	const { status, message } = (error ?? {}) as {
		status?: number
		message?: string
	}
	if (status === 403) return 'Seuls les admins changent ces choix.'
	if (status === 422 && message?.includes('Claude Code token'))
		return "Choix refusé : ton fournisseur Anthropic est un jeton Claude Code, que les étapes ne peuvent pas utiliser. Ajoute une clé API Anthropic, ou choisis le modèle d'un autre fournisseur."
	if (status === 422 && message?.includes('no such account'))
		return "Choix refusé : un compte choisi n'est plus utilisable pour cette étape. Choisis-en un autre."
	if (status === 422)
		return "Choix refusé : un fournisseur n'annonce pas ce modèle, ou le modèle ne sait pas faire cette étape."
	return "L'enregistrement a échoué. Réessaie."
}
