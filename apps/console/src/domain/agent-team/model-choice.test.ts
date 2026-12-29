import { describe, expect, it } from 'vitest'
import {
	badgesOf,
	currentProviderLabel,
	firstChoice,
	initialsOf,
	kindSource,
	lacksProvider,
	modelChoiceGroups,
	modelLabel,
	NO_PROVIDER_LABEL,
} from '#/domain/agent-team/model-choice'
import type { Provider } from '#/domain/providers/model'
import { HARNESS_LIST, keyResponse } from '#/test-utils/harnesses'

const PERSO: Provider = {
	id: 'p1',
	name: 'Perso',
	type: 'claude_code',
	kind: 'anthropic',
	scope: 'personal',
	enabled: true,
	key: keyResponse('anthropic', { id: 'p1' }),
}
const TEAM: Provider = {
	...PERSO,
	id: 'o1',
	name: 'Équipe',
	type: 'anthropic',
	scope: 'organization',
}
const OFF: Provider = { ...TEAM, id: 'off', enabled: false }
const LOCAL: Provider = {
	...TEAM,
	id: 'local',
	type: 'openai_compatible',
	kind: 'openai_compatible',
}
const { harnesses } = HARNESS_LIST

describe('model choice', () => {
	it('lists the models of each provider an agent can use', () => {
		const groups = modelChoiceGroups(harnesses, [TEAM, PERSO, OFF, LOCAL])
		expect(groups.map((group) => [group.providerKey, group.label])).toEqual([
			['o1', 'Équipe · Anthropic API (organisation)'],
			['p1', 'Perso · Claude Code (personnel)'],
		])
		expect(groups[0]?.models).toEqual(harnesses[0]?.models)
		expect(modelChoiceGroups(harnesses, [])).toEqual([])
	})

	it('names a kind after its only provider, and counts them otherwise', () => {
		expect(kindSource('anthropic', [PERSO, OFF, LOCAL])).toEqual({
			type: 'claude_code',
			name: 'Perso',
			detail: 'Claude Code · Personnel',
			label: 'Perso · Claude Code (personnel)',
		})
		expect(kindSource('anthropic', [PERSO, TEAM])).toMatchObject({
			type: 'anthropic',
			name: 'Anthropic',
			detail: '2 fournisseurs',
		})
		expect(kindSource('openai', [PERSO], 'Codex')).toEqual({
			type: 'openai',
			name: 'Codex',
			detail: undefined,
			label: 'Codex',
		})
	})

	it('starts on the default model of the first usable provider', () => {
		expect(firstChoice(harnesses, [LOCAL, OFF, PERSO])).toEqual({
			model: 'claude-sonnet-5-5',
			providerKey: 'p1',
		})
		expect(firstChoice(harnesses, [OFF])).toEqual({
			model: '',
			providerKey: '',
		})
	})

	it('writes model names a person reads', () => {
		for (const [id, label] of [
			['claude-sonnet-5-5', 'Claude Sonnet 5.5'],
			['claude-opus-5', 'Claude Opus 5'],
			['gpt-6-sol', 'GPT-6 Sol'],
			['gpt-6.1-sol', 'GPT-6.1 Sol'],
			['gemini-3.1-pro', 'Gemini 3.1 Pro'],
			['devstral-2', 'Devstral 2'],
			['Claude Sonnet 5.5', 'Claude Sonnet 5.5'],
		] as const)
			expect(modelLabel(id)).toBe(label)
	})

	it('shortens a provider name to two letters', () => {
		expect(initialsOf('Équipe produit')).toBe('ÉP')
		expect(initialsOf('Perso')).toBe('PE')
		expect(initialsOf('••••wxyz')).toBe('WX')
	})

	it('tells apart the accounts whose names start alike', () => {
		expect(
			badgesOf(['Claude api perso', 'Claide api OSS', 'Mistral Nath']),
		).toEqual(['CP', 'CO', 'MN'])
		expect(badgesOf(['Perso', 'Personnel', 'Équipe'])).toEqual([
			'P1',
			'P2',
			'ÉQ',
		])
	})

	it('says which provider serves the agent', () => {
		const label = (providerKey: string, loading = false) =>
			currentProviderLabel(providerKey, { providers: [PERSO, OFF], loading })
		expect(label('')).toBe(NO_PROVIDER_LABEL)
		expect(label('p1')).toBe('Perso · Claude Code (personnel)')
		expect(label('off')).toBe(
			'Équipe · Anthropic API (organisation) · désactivé',
		)
		expect(label('gone')).toBe("Fournisseur d'une autre personne, ou supprimé")
		expect(label('gone', true)).toBe('Chargement du fournisseur…')
	})

	it('flags an agent that no provider can serve', () => {
		const lacks = (config: Record<string, unknown>, archived = false) =>
			lacksProvider({ archived, config }, [TEAM, OFF])
		expect(lacks({})).toBe(true)
		expect(lacks({ providerKey: '', fallbackProviderKey: 'o1' })).toBe(true)
		expect(lacks({}, true)).toBe(false)
		expect(lacks({ providerKey: 'o1' })).toBe(false)
		expect(lacks({ providerKey: 'off' })).toBe(true)
		expect(lacks({ providerKey: 'off', fallbackProviderKey: 'o1' })).toBe(false)
		expect(lacks({ providerKey: 'someone-else' })).toBe(false)
	})
})
