import { describe, expect, it } from 'vitest'
import type { Schemas } from '#/api/api.client'
import { kindSource, providerSource } from '#/domain/agent-team/model-choice'
import { type ProviderKind, providersOf } from '#/domain/providers/model'
import {
	accountChoice,
	accountsFor,
	assignmentsOf,
	catalogGroups,
	choiceOf,
	decodeRef,
	describeAssignmentsError,
	draftOf,
	encodeRef,
	fallbackDraftOf,
	fallbacksOf,
	firstFallback,
	harnessGroups,
	isFallbackRole,
	missingRoles,
	prefillOf,
	ROLE_GROUPS,
	ROLE_SPECS,
	type RoleSpec,
	refValue,
	SILENT_ACCOUNT,
	sameFallbacks,
	suggestedDraft,
	withCurrent,
	withFirstFallback,
} from '#/domain/providers/roles'
import { keyResponse } from '#/test-utils/harnesses'

const ASSIGNMENTS: Schemas.ModelAssignmentsDto = {
	extractor: { provider: 'mistral', model: 'mistral-small-latest' },
	judge: { provider: 'mistral', model: 'mistral-small-latest' },
	writer: { provider: 'openai_compatible', model: 'qwen3:32b' },
	embeddings: { provider: 'mistral', model: 'mistral-embed' },
	captain: null,
	executor: 'claude-sonnet-5-5',
}

function model(
	id: string,
	provider: Schemas.ProviderKindDto,
	capabilities: Partial<Schemas.CapabilitiesResponse> = {},
	key_ids: string[] = [`key-${provider}`],
): Schemas.ModelResponse {
	return {
		id,
		provider,
		key_ids,
		display_name: id,
		capabilities: {
			chat: false,
			embeddings: false,
			ocr: false,
			transcription: false,
			image_input: false,
			pdf_input: false,
			...capabilities,
		},
	}
}

const spec = (key: RoleSpec['key']) =>
	ROLE_SPECS.find((s) => s.key === key) as RoleSpec
const source = (kind: ProviderKind, name?: string) => kindSource(kind, [], name)
const all = () => true
const account = (
	kind: ProviderKind,
	extra: Partial<Schemas.KeyResponse> = {},
	scope: 'organization' | 'personal' = 'organization',
) => {
	const [provider] = providersOf(
		[{ kind, strategy: 'priority', keys: [keyResponse(kind, extra)] }],
		scope,
	)
	if (!provider) throw new Error('no provider')
	return provider
}

describe('model roles', () => {
	it('places every step in exactly one group', () => {
		const grouped = ROLE_GROUPS.flatMap((group) => group.roles)
		expect([...grouped].sort()).toEqual(ROLE_SPECS.map((s) => s.key).sort())
	})

	it('round-trips a model reference, even with a slash or a colon in the id', () => {
		const ref = {
			provider: 'openai_compatible' as const,
			model: 'org/qwen3:32b',
		}
		expect(decodeRef(encodeRef(ref))).toEqual(ref)
		expect(decodeRef('')).toBeNull()
		const pinned = { ...ref, key_id: 'o2' }
		expect(encodeRef(pinned)).toBe('openai_compatible@o2|org/qwen3:32b')
		expect(decodeRef(encodeRef(pinned))).toEqual(pinned)
	})

	it('builds a draft from the assignments and back', () => {
		const draft = draftOf(ASSIGNMENTS)
		expect(draft.writer).toBe('openai_compatible|qwen3:32b')
		expect(draft.captain).toBe('')
		expect(draft.executor).toBe('claude-sonnet-5-5')
		expect(assignmentsOf(draft)).toEqual({
			...ASSIGNMENTS,
			integrator: null,
			reader: null,
			router: null,
			transcriber: null,
		})
	})

	it('assigns the Routeur, a chat role that may stay without a model', () => {
		const router = spec('router')
		expect(router.label).toBe('Routeur')
		expect(router.capability).toBe('chat')
		expect(router.unset).toBeDefined()
		const draft = {
			...draftOf(ASSIGNMENTS),
			router: 'anthropic|claude-haiku-5-5',
		}
		expect(assignmentsOf(draft)?.router).toEqual({
			provider: 'anthropic',
			model: 'claude-haiku-5-5',
		})
		expect(missingRoles(draftOf(ASSIGNMENTS))).toEqual([])
	})

	it('omits the executor when none is chosen', () => {
		const body = assignmentsOf({ ...draftOf(ASSIGNMENTS), executor: '' })
		expect(body && 'executor' in body).toBe(false)
	})

	it('lists the required roles still without a model', () => {
		const empty = draftOf(null)
		expect(missingRoles(empty).map((s) => s.key)).toEqual([
			'extractor',
			'writer',
			'judge',
			'embeddings',
		])
		expect(assignmentsOf(empty)).toBeNull()
		expect(missingRoles(draftOf(ASSIGNMENTS))).toEqual([])
	})

	it('offers the models able to serve a role, account by account', () => {
		const team = account('anthropic', { id: 'o1', label: 'Équipe' })
		const oss = account('anthropic', { id: 'o2', label: 'OSS' })
		const mistral = account('mistral')
		const openai = account('openai')
		const models = [
			model('mistral-small-latest', 'mistral', { chat: true }),
			model('mistral-ocr-latest', 'mistral', { ocr: true }),
			model('gpt-ocr', 'openai', { ocr: true }),
			model('claude-sonnet-5-5', 'anthropic', { chat: true }, ['o1', 'o2']),
			model('claude-opus-5-5', 'anthropic', { chat: true }, ['o2']),
			model('qwen3:32b', 'openai_compatible', { chat: true }, []),
		]
		const writer = [team, oss, mistral]
		expect(catalogGroups(spec('writer'), models, writer)).toEqual([
			{
				...providerSource(team),
				providerKey: 'anthropic@o1',
				models: ['claude-sonnet-5-5'],
			},
			{
				...providerSource(oss),
				providerKey: 'anthropic@o2',
				models: ['claude-sonnet-5-5', 'claude-opus-5-5'],
			},
			{
				...providerSource(mistral),
				providerKey: 'mistral@key-mistral',
				models: ['mistral-small-latest'],
			},
			{
				...source('openai_compatible'),
				providerKey: 'openai_compatible',
				models: ['qwen3:32b'],
			},
		])
		expect(
			catalogGroups(spec('reader'), models, [mistral, openai]).flatMap(
				(group) => group.models,
			),
		).toEqual(['mistral-ocr-latest'])
		expect(catalogGroups(spec('executor'), models, writer)).toEqual([])
		expect(catalogGroups(spec('writer'), [], [team, oss], ['o2'])).toEqual([
			{
				...providerSource(oss),
				providerKey: 'anthropic@o2',
				models: [],
				problem: SILENT_ACCOUNT,
			},
		])
	})

	it('keeps the accounts a step can call', () => {
		const providers = [
			account('anthropic', { id: 'api' }),
			account('anthropic', { id: 'off', enabled: false }),
			account('anthropic', { id: 'token', auth: 'subscription' }, 'personal'),
			account('mistral', { id: 'mine' }, 'personal'),
			account('openai', { id: 'gpt' }),
		]
		const ids = (key: RoleSpec['key']) =>
			accountsFor(spec(key), providers).map(({ id }) => id)
		expect(ids('writer')).toEqual(['api', 'mine', 'gpt'])
		expect(ids('embeddings')).toEqual(['gpt'])
		expect(ids('transcriber')).toEqual(['mine', 'gpt'])
		expect(ids('reader')).toEqual(['mine'])
	})

	it('finds the account of a choice', () => {
		const team = account('anthropic', { id: 'o1' })
		const oss = account('anthropic', { id: 'o2' })
		expect(accountChoice('anthropic@o2|a', [team, oss])).toMatchObject({
			choice: { model: 'a', providerKey: 'anthropic@o2' },
			account: oss,
			gone: false,
		})
		expect(accountChoice('anthropic@gone|a', [team])).toMatchObject({
			account: undefined,
			gone: true,
		})
		expect(accountChoice('anthropic|a', [team])).toMatchObject({
			choice: { model: 'a', providerKey: 'anthropic@o1' },
			account: team,
		})
		expect(accountChoice('anthropic|a', [team, oss])).toMatchObject({
			choice: { model: 'a', providerKey: 'anthropic' },
			candidates: 2,
			gone: false,
		})
	})

	it('offers the models of each harness with a key to the executor', () => {
		const codex = {
			id: 'codex' as const,
			name: 'Codex',
			provider: 'openai' as const,
			default_model: 'gpt-5.5',
			models: ['gpt-5.5'],
		}
		expect(harnessGroups([codex], source, all)).toEqual([
			{
				...source('openai', 'Codex'),
				providerKey: 'codex',
				models: ['gpt-5.5'],
			},
		])
		expect(harnessGroups([codex], source, () => false)).toEqual([])
	})

	it('keeps the current choice when the catalog does not list it', () => {
		const mistral = { ...source('mistral'), providerKey: 'mistral' }
		const groups = [{ ...mistral, models: ['a'] }]
		const old = choiceOf('mistral|old')
		expect(withCurrent([], old, source('mistral'))).toEqual([
			{ ...mistral, models: ['old'] },
		])
		expect(withCurrent(groups, old, source('mistral'))).toEqual([
			{ ...mistral, models: ['old', 'a'] },
		])
		expect(withCurrent(groups, choiceOf('mistral|a'), undefined)).toBe(groups)
		expect(withCurrent(groups, choiceOf(''), undefined)).toBe(groups)
		expect(withCurrent(groups, choiceOf('openai|gpt'), undefined)).toBe(groups)
	})

	it('turns a choice into the value it came from', () => {
		expect(refValue(choiceOf('mistral|a|b'))).toBe('mistral|a|b')
		expect(refValue(choiceOf('mistral@o2|a'))).toBe('mistral@o2|a')
		expect(refValue(choiceOf(''))).toBe('')
	})

	it('explains a refused save', () => {
		expect(describeAssignmentsError({ status: 422 })).toMatch(/Choix refusé/)
		expect(describeAssignmentsError({ status: 403 })).toMatch(/admins/)
		expect(
			describeAssignmentsError({
				status: 422,
				message: 'anthropic is only connected with a Claude Code token, which…',
			}),
		).toMatch(/clé API Anthropic/)
		expect(
			describeAssignmentsError({
				status: 422,
				message: 'anthropic has no such account you can use for this role',
			}),
		).toMatch(/plus utilisable/)
	})

	it('reads, edits and sends the fallback chain of a role', () => {
		const chained: Schemas.ModelAssignmentsDto = {
			...ASSIGNMENTS,
			fallbacks: {
				writer: [
					{ provider: 'anthropic', model: 'claude-haiku-5-5' },
					{ provider: 'openai', model: 'gpt-5-mini' },
				],
			},
		}
		const saved = fallbackDraftOf(chained)
		expect(firstFallback(saved, 'writer')).toBe('anthropic|claude-haiku-5-5')
		expect(firstFallback(saved, 'judge')).toBe('')

		const changed = withFirstFallback(saved, 'writer', 'mistral|small')
		expect(changed.writer).toEqual(['mistral|small', 'openai|gpt-5-mini'])
		expect(sameFallbacks(saved, changed)).toBe(false)
		expect(sameFallbacks(saved, fallbackDraftOf(chained))).toBe(true)

		const removed = withFirstFallback(saved, 'writer', '')
		expect(removed.writer).toEqual(['openai|gpt-5-mini'])
		const added = withFirstFallback({}, 'judge', 'mistral|small')
		expect(fallbacksOf(added)).toEqual({
			judge: [{ provider: 'mistral', model: 'small' }],
		})
		expect(fallbacksOf(withFirstFallback({}, 'judge', ''))).toEqual({})

		const draft = draftOf(ASSIGNMENTS)
		expect(assignmentsOf(draft)).not.toHaveProperty('fallbacks')
		expect(assignmentsOf(draft, {})).toHaveProperty('fallbacks', {})
		expect(assignmentsOf(draft, saved)?.fallbacks?.writer).toHaveLength(2)
	})

	it('allows a fallback on chat roles only', () => {
		expect(isFallbackRole('writer')).toBe(true)
		expect(isFallbackRole('captain')).toBe(true)
		expect(isFallbackRole('embeddings')).toBe(false)
		expect(isFallbackRole('executor')).toBe(false)
	})

	describe('suggested models', () => {
		const priced = (
			provider: Schemas.ProviderKindDto,
			id: string,
			input: number | null,
			capabilities: Partial<Schemas.CapabilitiesResponse> = { chat: true },
		): Schemas.ModelResponse => ({
			provider,
			id,
			key_ids: [],
			display_name: id,
			capabilities: {
				chat: false,
				embeddings: false,
				transcription: false,
				image_input: false,
				pdf_input: false,
				ocr: false,
				...capabilities,
			},
			price:
				input === null
					? null
					: {
							custom: false,
							input_per_mtok_micros: input,
							output_per_mtok_micros: input * 5,
						},
		})
		const CLAUDE = [
			priced('anthropic', 'claude-opus-5-5', 4_000_000),
			priced('anthropic', 'claude-haiku-5-5', 100_000),
			priced('anthropic', 'claude-fable-5-1', 10_000_000),
			priced('anthropic', 'claude-sonnet-5-5', 2_000_000),
		]

		it('gives short checks the cheapest model and reading and writing the median one', () => {
			const draft = suggestedDraft(CLAUDE)
			expect(draft.judge).toBe('anthropic|claude-haiku-5-5')
			expect(draft.router).toBe('anthropic|claude-haiku-5-5')
			expect(draft.extractor).toBe('anthropic|claude-sonnet-5-5')
			expect(draft.writer).toBe('anthropic|claude-sonnet-5-5')
			expect(Object.values(draft)).not.toContain('anthropic|claude-fable-5-1')
		})

		it('leaves the Capitaine and the Intégrateur on the Rédacteur', () => {
			const draft = suggestedDraft(CLAUDE)
			expect(draft.captain).toBeUndefined()
			expect(draft.integrator).toBeUndefined()
		})

		it('ignores unpriced and local models', () => {
			const draft = suggestedDraft([
				priced('openai_compatible', 'qwen3:32b', 0),
				priced('mistral', 'mistral-unknown', null),
				priced('mistral', 'mistral-medium-3.5', 400_000),
			])
			expect(draft.judge).toBe('mistral|mistral-medium-3.5')
			expect(draft.writer).toBe('mistral|mistral-medium-3.5')
		})

		it('takes embeddings, transcription and reading from another provider when needed', () => {
			const draft = suggestedDraft([
				...CLAUDE,
				priced('mistral', 'mistral-embed', 10_000, { embeddings: true }),
				priced('mistral', 'voxtral-mini', null, { transcription: true }),
				priced('mistral', 'mistral-ocr-latest', null, { ocr: true }),
			])
			expect(draft.judge).toBe('anthropic|claude-haiku-5-5')
			expect(draft.embeddings).toBe('mistral|mistral-embed')
			expect(draft.transcriber).toBe('mistral|voxtral-mini')
			expect(draft.reader).toBe('mistral|mistral-ocr-latest')
		})

		it('suggests nothing without a cloud catalog', () => {
			expect(suggestedDraft([])).toEqual({})
		})

		it('prefills only the roles still without a model', () => {
			const saved = draftOf(ASSIGNMENTS)
			const prefill = prefillOf(saved, suggestedDraft(CLAUDE))
			expect(prefill.extractor).toBeUndefined()
			expect(prefill.router).toBe('anthropic|claude-haiku-5-5')
		})
	})
})
