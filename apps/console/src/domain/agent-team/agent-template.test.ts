import { describe, expect, it } from 'vitest'
import {
	hasUsableAgent,
	wizardFromTemplate,
} from '#/domain/agent-team/agent-template'
import { buildCreateRequest } from '#/domain/agent-team/wizard'
import { AUDIT_TESTS } from '#/test-utils/agent-templates'
import { teamAgent } from '#/test-utils/team-agents'

describe('agent templates', () => {
	it('fill the agent from the template under the chosen name, with no grant', () => {
		const state = wizardFromTemplate(AUDIT_TESTS, 'Vérif', [
			'gherkin',
			'humanizer',
		])
		expect(state).toMatchObject({
			step: 'template',
			template: 'audit-tests',
			name: 'Vérif',
			role: 'Ingénieur',
			title: 'Repère les tests manquants.',
			model: 'claude-sonnet-5-5',
			instr: "Tu es l'agent d'audit des tests de l'équipe.",
			skills: ['gherkin'],
			hue: 150,
			connectors: [],
			repositories: [],
		})
		const request = buildCreateRequest(state, 'verif', ['github'])
		expect(request.hue).toBe(150)
		expect(request.connector_grants).toEqual([])
		expect(request).not.toHaveProperty('repository_grants')
	})

	it('count only active specialized agents as usable', () => {
		expect(hasUsableAgent([])).toBe(false)
		expect(
			hasUsableAgent([
				teamAgent('a', 'A', { paused: true }),
				teamAgent('b', 'B', { archived: true }),
			]),
		).toBe(false)
		expect(
			hasUsableAgent([teamAgent('g', 'Généraliste', { generalist: true })]),
		).toBe(false)
		expect(hasUsableAgent([teamAgent('c', 'C')])).toBe(true)
	})
})
