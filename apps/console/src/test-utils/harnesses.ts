import type { Schemas } from '#/api/api.client'
import {
	type ModelChoiceGroup,
	providerSource,
} from '#/domain/agent-team/model-choice'
import { providersOf } from '#/domain/providers/model'

export const HARNESS_LIST: Schemas.HarnessListResponse = {
	harnesses: [
		{
			id: 'claude-code',
			name: 'Claude Code',
			provider: 'anthropic',
			default_model: 'claude-sonnet-5-5',
			models: ['claude-opus-5', 'claude-sonnet-5-5', 'claude-haiku-5-5'],
		},
		{
			id: 'codex',
			name: 'Codex',
			provider: 'openai',
			default_model: 'gpt-6-sol',
			models: ['gpt-6-sol', 'gpt-6-mini'],
		},
		{
			id: 'mistral-vibe',
			name: 'Mistral Vibe',
			provider: 'mistral',
			default_model: 'devstral-2',
			models: ['devstral-2', 'mistral-large'],
		},
		{
			id: 'antigravity',
			name: 'Antigravity',
			provider: 'google',
			default_model: 'gemini-3-pro',
			models: ['gemini-3-pro', 'gemini-3-flash'],
		},
	],
}

export function keyResponse(
	kind: Schemas.ProviderKindDto,
	extra: Partial<Schemas.KeyResponse> = {},
): Schemas.KeyResponse {
	return {
		id: `key-${kind}`,
		kind,
		auth: 'api_key',
		label: '',
		base_url: null,
		preview: 'abcd',
		priority: 0,
		enabled: true,
		cooldown_until: null,
		last_used_at: null,
		created_by: 'user-1',
		updated_at: '2026-11-01T00:00:00Z',
		...extra,
	}
}

export function personalKey(
	kind: Schemas.ProviderKindDto,
	preview = 'sk-…abcd',
): Schemas.UserProviderGroupResponse {
	return {
		kind,
		strategy: 'priority',
		keys: [keyResponse(kind, { preview })],
		default_model: null,
		is_default: false,
	}
}

export function choiceGroup(
	kind: Schemas.ProviderKindDto,
	label: string,
	models: ReadonlyArray<string>,
): ModelChoiceGroup {
	const [provider] = providersOf(
		[{ kind, strategy: 'priority', keys: [keyResponse(kind, { label })] }],
		'organization',
	)
	if (!provider) throw new Error(`no provider for ${kind}`)
	return {
		...providerSource(provider),
		providerKey: provider.id,
		models,
	}
}

export const HARNESS_ROUTES = {
	'GET /api/v1/harnesses': HARNESS_LIST,
	'GET /api/v1/me/providers': { providers: [personalKey('openai')] },
	'GET /api/v1/providers': { providers: [] },
}
