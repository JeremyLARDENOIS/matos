import type { Schemas } from '#/api/api.client'
import { formatInstantShort } from '#/lib/format'

export type ProviderKind = Schemas.ProviderKindDto
export type ProviderKey = Schemas.KeyResponse
export type RoutingStrategy = Schemas.RoutingStrategyDto
export type ProviderGroup = Schemas.ProviderGroupResponse

export type ProviderTypeId = ProviderKind | 'claude_code'
export type ProviderScope = 'organization' | 'personal'

export interface ProviderType {
	id: ProviderTypeId
	kind: ProviderKind
	name: string
	secretLabel: string
	secretHelp?: string
	secretRequired: boolean
	needsBaseUrl: boolean
	baseUrlHelp?: string
}

const SETUP_TOKEN_PREFIX = 'sk-ant-oat'

const apiType = (
	kind: ProviderKind,
	name: string,
	extra: Partial<ProviderType> = {},
): ProviderType => ({
	id: kind,
	kind,
	name,
	secretLabel: 'Clé API',
	secretRequired: true,
	needsBaseUrl: false,
	...extra,
})

export const PROVIDER_TYPES: ReadonlyArray<ProviderType> = [
	apiType('anthropic', 'Anthropic API'),
	apiType('anthropic', 'Claude Code', {
		id: 'claude_code',
		secretLabel: 'Jeton Claude Code',
		secretHelp:
			'Lance « claude setup-token » dans ton terminal, puis colle le jeton affiché. Ce jeton sert seulement les agents qui travaillent sur un dépôt.',
	}),
	apiType('openai', 'OpenAI'),
	apiType('mistral', 'Mistral'),
	apiType('google', 'Google Gemini'),
	apiType('openai_compatible', 'Compatible OpenAI', {
		secretHelp:
			'Facultative. Ce type sert aux étapes : aucun agent ne peut encore l’utiliser.',
		secretRequired: false,
		needsBaseUrl: true,
		baseUrlHelp:
			'ex. Gemini : https://generativelanguage.googleapis.com/v1beta/openai',
	}),
]

export function providerType(id: ProviderTypeId): ProviderType {
	return PROVIDER_TYPES.find((type) => type.id === id) as ProviderType
}

const KIND_NAMES: Readonly<Record<ProviderKind, string>> = {
	anthropic: 'Anthropic',
	mistral: 'Mistral',
	openai: 'OpenAI',
	google: 'Google Gemini',
	openai_compatible: 'Compatible OpenAI',
}

export function kindName(kind: ProviderKind): string {
	return KIND_NAMES[kind]
}

export interface Provider {
	id: string
	name: string
	type: ProviderTypeId
	kind: ProviderKind
	scope: ProviderScope
	enabled: boolean
	key: ProviderKey
}

export const SCOPE_NAMES: Readonly<Record<ProviderScope, string>> = {
	organization: 'Organisation',
	personal: 'Personnel',
}

export function maskedPreview(preview: string): string {
	return preview ? `••••${preview}` : 'Aucune clé'
}

export function providersOf(
	groups: ReadonlyArray<ProviderGroup>,
	scope: ProviderScope,
): ReadonlyArray<Provider> {
	return groups.flatMap((group) =>
		group.keys.map((key) => ({
			id: key.id,
			name: key.label.trim() || maskedPreview(key.preview),
			type:
				key.kind === 'anthropic' && key.auth === 'subscription'
					? 'claude_code'
					: key.kind,
			kind: key.kind,
			scope,
			enabled: key.enabled,
			key,
		})),
	)
}

/** Un jeton Claude Code n'ouvre que Claude Code : aucune étape ne peut l'appeler directement. */
export function isTokenOnly(
	kind: ProviderKind,
	providers: ReadonlyArray<Provider>,
): boolean {
	const enabled = providers.filter(
		(provider) => provider.enabled && provider.kind === kind,
	)
	return (
		enabled.length > 0 &&
		enabled.every((provider) => provider.type === 'claude_code')
	)
}

export function providerLabel({ name, type, scope }: Provider): string {
	return `${name} · ${providerType(type).name} (${SCOPE_NAMES[scope].toLowerCase()})`
}

export function credentialOf({ type, key }: Provider): string {
	if (key.base_url) return key.base_url
	if (!key.preview) return 'Aucune clé'
	const noun = type === 'claude_code' ? 'jeton' : 'clé'
	return `${noun} ${maskedPreview(key.preview)}`
}

export const STRATEGIES: ReadonlyArray<{
	value: RoutingStrategy
	label: string
}> = [
	{ value: 'priority', label: 'Priorité' },
	{ value: 'round_robin', label: 'Tourniquet' },
	{ value: 'most_remaining', label: 'Moins sollicitée' },
	{ value: 'sticky', label: 'Fidèle' },
]

export const MAX_PRIORITY = 100

export function pausedUntil(key: ProviderKey, now: number): Date | null {
	if (!key.cooldown_until) return null
	const until = new Date(key.cooldown_until)
	return until.getTime() > now ? until : null
}

export const formatInstant = (iso: string): string => formatInstantShort(iso)

export interface ProviderDraft {
	type: ProviderTypeId
	name: string
	secret: string
	baseUrl: string
	scope: ProviderScope
	priority: string
}

export function emptyDraft(scope: ProviderScope): ProviderDraft {
	return {
		type: 'anthropic',
		name: '',
		secret: '',
		baseUrl: '',
		scope,
		priority: '',
	}
}

export function draftOf(provider: Provider): ProviderDraft {
	return {
		...emptyDraft(provider.scope),
		type: provider.type,
		name: provider.key.label,
		priority: String(provider.key.priority),
	}
}

function parsePriority(raw: string): number | null | 'invalid' {
	const text = raw.trim()
	if (text === '') return null
	if (!/^\d+$/.test(text)) return 'invalid'
	const value = Number(text)
	return value > MAX_PRIORITY ? 'invalid' : value
}

export function validateEdit(draft: ProviderDraft): string | null {
	const name = draft.name.trim()
	if (name === '') return 'Le nom est obligatoire.'
	if (name.length > 100) return 'Le nom fait 100 caractères au plus.'
	if (parsePriority(draft.priority) === 'invalid') {
		return `La priorité doit être un entier entre 0 et ${MAX_PRIORITY}.`
	}
	return null
}

export function validateDraft(draft: ProviderDraft): string | null {
	const type = providerType(draft.type)
	const secret = draft.secret.trim()
	const problem = validateEdit(draft)
	if (problem) return problem
	if (type.secretRequired && secret === '') {
		return `${type.id === 'claude_code' ? 'Le jeton Claude Code' : 'La clé API'} est obligatoire.`
	}
	const setupToken = secret.startsWith(SETUP_TOKEN_PREFIX)
	if (type.id === 'claude_code' && !setupToken) {
		return `Ce n'est pas un jeton Claude Code : il commence par ${SETUP_TOKEN_PREFIX}.`
	}
	if (type.id === 'anthropic' && setupToken) {
		return "C'est un jeton Claude Code : choisis le type Claude Code."
	}
	if (type.needsBaseUrl && !/^https?:\/\/[^\s/]+/i.test(draft.baseUrl.trim())) {
		return "L'URL de base doit commencer par https://"
	}
	return null
}

export function buildAddBody(draft: ProviderDraft): Schemas.AddKeyRequest {
	return {
		label: draft.name.trim(),
		...(draft.secret.trim() ? { api_key: draft.secret.trim() } : {}),
		...(providerType(draft.type).needsBaseUrl
			? { base_url: draft.baseUrl.trim() }
			: {}),
	}
}

export function buildEditBody(draft: ProviderDraft): Schemas.UpdateKeyRequest {
	const priority = parsePriority(draft.priority)
	return {
		label: draft.name.trim(),
		...(typeof priority === 'number' ? { priority } : {}),
	}
}

function statusOf(error: unknown): number | undefined {
	return (error as { status?: number } | null)?.status
}

const FORBIDDEN = "Tu n'as pas le droit de gérer ce fournisseur."
const GONE = "Ce fournisseur n'existe plus."

export function describeSaveError(error: unknown): string {
	switch (statusOf(error)) {
		case 422:
			return "Paramètres refusés : vérifie la clé, l'URL de base et le nom."
		case 403:
			return FORBIDDEN
		case 404:
			return GONE
		default:
			return "L'enregistrement a échoué. Réessaie."
	}
}

export function describeDeleteError(error: unknown): string {
	switch (statusOf(error)) {
		case 404:
			return GONE
		case 403:
			return FORBIDDEN
		default:
			return 'La suppression a échoué. Réessaie.'
	}
}

export function describeTestError(error: unknown): string {
	switch (statusOf(error)) {
		case 404:
			return GONE
		case 403:
			return FORBIDDEN
		default:
			return 'Le test a échoué. Réessaie.'
	}
}
