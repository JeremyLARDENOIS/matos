import { describe, expect, it } from 'vitest'
import {
	credentialOf,
	emptyDraft,
	providerLabel,
	providersOf,
	validateDraft,
} from '#/domain/providers/model'
import { keyResponse } from '#/test-utils/harnesses'

const group = (keys: ReturnType<typeof keyResponse>[]) => ({
	kind: 'anthropic' as const,
	strategy: 'priority' as const,
	keys,
})

describe('providersOf', () => {
	it('names a setup-token provider Claude Code, only at Anthropic', () => {
		const typeOf = (key: ReturnType<typeof keyResponse>) =>
			providersOf([group([key])], 'personal')[0]?.type
		const subscription = { auth: 'subscription' } as const
		expect(typeOf(keyResponse('anthropic', subscription))).toBe('claude_code')
		expect(typeOf(keyResponse('anthropic'))).toBe('anthropic')
		expect(typeOf(keyResponse('mistral', subscription))).toBe('mistral')
	})

	it('tells two providers of the same type apart', () => {
		const keys = [
			keyResponse('anthropic', { id: 'o1', label: 'Équipe' }),
			keyResponse('anthropic', { id: 'o2', preview: 'wxyz' }),
		]
		const providers = providersOf([group(keys)], 'organization')
		expect(providers.map(providerLabel)).toEqual([
			'Équipe · Anthropic API (organisation)',
			'••••wxyz · Anthropic API (organisation)',
		])
		expect(providers.map(credentialOf)).toEqual([
			'clé ••••abcd',
			'clé ••••wxyz',
		])
	})
})

describe('validateDraft', () => {
	const draft = {
		...emptyDraft('personal'),
		name: 'Perso',
		secret: 'sk-ant-api03-x',
	}

	it('asks for a name and a secret', () => {
		expect(validateDraft(draft)).toBeNull()
		expect(validateDraft({ ...draft, name: ' ' })).toMatch(/nom est oblig/)
		expect(validateDraft({ ...draft, secret: '' })).toMatch(/clé API est oblig/)
		expect(
			validateDraft({ ...draft, type: 'claude_code', secret: '' }),
		).toMatch(/jeton Claude Code est obligatoire/)
	})

	it('keeps a setup token and an API key in their own type', () => {
		const token = 'sk-ant-oat01-x'
		expect(validateDraft({ ...draft, secret: token })).toMatch(
			/choisis le type Claude Code/,
		)
		expect(validateDraft({ ...draft, type: 'claude_code' })).toMatch(
			/pas un jeton Claude Code/,
		)
		expect(
			validateDraft({ ...draft, type: 'claude_code', secret: token }),
		).toBeNull()
	})

	it('asks a compatible server for its URL, not for a key', () => {
		const local = { ...draft, type: 'openai_compatible', secret: '' } as const
		expect(validateDraft(local)).toMatch(/URL de base/)
		expect(
			validateDraft({ ...local, baseUrl: 'http://ollama:11434' }),
		).toBeNull()
	})
})
