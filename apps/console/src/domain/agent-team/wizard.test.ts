import { describe, expect, it } from 'vitest'
import {
	buildCreateRequest,
	buildWizardPatch,
	canAdvance,
	initialWizard,
	stepAfterName,
	stepBefore,
	toggled,
} from '#/domain/agent-team/wizard'
import { DEV } from '#/test-utils/team-agents'

describe('wizard', () => {
	it('asks for a name, then a starting point, then a template or a model', () => {
		const w = initialWizard()
		expect(canAdvance(w)).toBe(false)
		expect(canAdvance({ ...w, name: ' Zoé ' })).toBe(true)
		const named = { ...w, name: 'Zoé' }
		expect(canAdvance({ ...named, step: 'start' })).toBe(false)
		expect(canAdvance({ ...named, step: 'template' })).toBe(false)
		expect(canAdvance({ ...named, step: 'template', template: 'x' })).toBe(true)
		expect(canAdvance({ ...named, step: 'config' })).toBe(true)
		expect(canAdvance({ ...named, step: 'config', model: 'gpt-6-sol' })).toBe(
			true,
		)
		expect(canAdvance({ ...w, step: 'config' })).toBe(false)
	})

	it('goes straight to the templates when one is already chosen', () => {
		expect(stepAfterName(initialWizard())).toBe('start')
		expect(stepAfterName(initialWizard('securite'))).toBe('template')
		expect(stepBefore('template')).toBe('start')
		expect(stepBefore('config')).toBe('start')
		expect(stepBefore('start')).toBe('name')
	})

	it('starts with no connector and no parent', () => {
		const w = initialWizard()
		expect(w.connectors).toEqual([])
		expect(w.reports).toBe('Aucun (direction)')
	})

	it('toggles list entries', () => {
		expect(toggled(['a'], 'b')).toEqual(['a', 'b'])
		expect(toggled(['a', 'b'], 'a')).toEqual(['b'])
	})

	it('builds the create request', () => {
		const w = {
			...initialWizard(),
			name: ' Zoé ',
			title: ' Relais ',
			instr: ' Fais ça ',
			reports: 'a-chief',
			connectors: ['Chatwoot', 'Slack'],
		}
		const body = buildCreateRequest(w, 'zoe', ['Chatwoot'])
		expect(body).toMatchObject({
			slug: 'zoe',
			name: 'Zoé',
			description: 'Relais',
			instructions: 'Fais ça',
			reports_to: 'a-chief',
			connector_grants: ['Chatwoot'],
			role: 'Général',
			model: '',
		})
		expect(typeof body.hue).toBe('number')
	})

	it('omits instructions when blank and maps the direction to null', () => {
		const body = buildCreateRequest(
			{ ...initialWizard(), name: 'Zoé' },
			'zoe',
			[],
		)
		expect(body).not.toHaveProperty('instructions')
		expect(body.reports_to).toBeNull()
		expect(body).not.toHaveProperty('repository_grants')
	})

	it('grants the chosen GitHub repositories at creation', () => {
		const body = buildCreateRequest(
			{ ...initialWizard(), name: 'Zoé', repositories: ['acme/web'] },
			'zoe',
			[],
		)
		expect(body.repository_grants).toEqual(['acme/web'])
	})

	it('builds the configuration patch sent after creation', () => {
		const patch = buildWizardPatch(
			{
				...initialWizard(),
				interval: 'Manuelle',
				skills: ['humanizer'],
			},
			DEV,
			'Codex',
		)
		expect(patch.config).toMatchObject({
			adapter: 'Codex',
			hb: false,
			title: 'Général',
		})
		expect(patch.skills).toEqual(['humanizer'])
		expect(patch.change_summary).toBe('configuration initiale')
	})
})
