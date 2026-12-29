import { describe, expect, it } from 'vitest'
import { type Harness, keySourceOf } from '#/domain/agent-team/harness'
import type { ProviderGroup } from '#/domain/providers/model'
import { runModelGroups } from '#/domain/tasks/run-model'
import { personalKey } from '#/test-utils/harnesses'

const harness = (
	id: Harness['id'],
	name: string,
	provider: Harness['provider'],
	models: string[],
): Harness => ({ id, name, provider, models, default_model: models[0] ?? '' })

const HARNESSES = [
	harness('claude-code', 'Claude Code', 'anthropic', ['claude-sonnet-5-5']),
	harness('codex', 'Codex', 'openai', ['gpt-6.1-sol', 'gpt-6-luna']),
	harness('antigravity', 'Antigravity', 'google', ['gemini-3.1-pro']),
]

const group = personalKey

const from =
	(
		mine: ReadonlyArray<ProviderGroup> | undefined,
		org: ReadonlyArray<ProviderGroup> | 'forbidden',
	) =>
	(kind: Harness['provider']) =>
		keySourceOf(kind, mine, org)

describe('runModelGroups', () => {
	it('offers the models of the harnesses whose provider has a key', () => {
		expect(
			runModelGroups(HARNESSES, from([group('openai')], [group('google')])),
		).toEqual([
			{ harness: 'Codex', models: ['gpt-6.1-sol', 'gpt-6-luna'] },
			{ harness: 'Antigravity', models: ['gemini-3.1-pro'] },
		])
	})

	it('offers nothing while the keys load or when none is connected', () => {
		expect(runModelGroups(HARNESSES, from(undefined, []))).toEqual([])
		expect(runModelGroups(HARNESSES, from([], []))).toEqual([])
	})

	it('keeps every harness when the organization keys cannot be read', () => {
		expect(runModelGroups(HARNESSES, from([], 'forbidden'))).toHaveLength(3)
	})
})
