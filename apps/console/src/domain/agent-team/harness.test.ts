import { describe, expect, it } from 'vitest'
import {
	adapterNameOf,
	type Harness,
	harnessOfModel,
	hasUsableKey,
	keySourceOf,
} from '#/domain/agent-team/harness'
import { personalKey } from '#/test-utils/harnesses'

const HARNESSES: ReadonlyArray<Harness> = [
	{
		id: 'claude-code',
		name: 'Claude Code',
		provider: 'anthropic',
		default_model: 'claude-sonnet-5-5',
		models: ['claude-sonnet-5-5', 'claude-haiku-5-5'],
	},
	{
		id: 'codex',
		name: 'Codex',
		provider: 'openai',
		default_model: 'gpt-6-sol',
		models: ['gpt-6-sol', 'gpt-6-mini'],
	},
]

describe('harness', () => {
	it('finds the harness of a model', () => {
		expect(harnessOfModel(HARNESSES, 'gpt-6-mini')?.id).toBe('codex')
		expect(harnessOfModel(HARNESSES, 'claude-opus-9')?.id).toBe('claude-code')
		expect(harnessOfModel(HARNESSES, 'mystere')).toBeUndefined()
	})

	it('derives the adapter name with fallbacks', () => {
		expect(adapterNameOf(HARNESSES, 'gpt-6-sol', '')).toBe('Codex')
		expect(adapterNameOf(HARNESSES, 'x', 'Codex')).toBe('Codex')
		expect(adapterNameOf(HARNESSES, 'x', 'Cursor')).toBe('Claude Code')
	})

	it('ignores the keys that are turned off', () => {
		const off = (group: ReturnType<typeof personalKey>) => ({
			...group,
			keys: group.keys.map((key) => ({ ...key, enabled: false })),
		})
		const mine = [off(personalKey('openai'))]
		expect(keySourceOf('openai', mine, []).kind).toBe('none')
		expect(keySourceOf('openai', mine, [personalKey('openai')]).kind).toBe(
			'organization',
		)
		expect(keySourceOf('openai', [], [off(personalKey('openai'))]).kind).toBe(
			'none',
		)
	})

	it('resolves the key source', () => {
		const mine = [personalKey('openai', 'sk-…ab')]
		expect(keySourceOf('openai', mine, [])).toEqual({
			kind: 'personal',
			preview: 'sk-…ab',
		})
		expect(keySourceOf('anthropic', mine, 'forbidden').kind).toBe(
			'organization-unknown',
		)
		expect(keySourceOf('anthropic', mine, []).kind).toBe('none')
		expect(keySourceOf('anthropic', undefined, []).kind).toBe('loading')
		expect(hasUsableKey({ kind: 'none' })).toBe(false)
	})
})
