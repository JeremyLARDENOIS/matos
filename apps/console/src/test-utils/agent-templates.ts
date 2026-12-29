import type { Schemas } from '#/api/api.client'

export function agentTemplate(
	slug: string,
	name: string,
	extra: Partial<Schemas.TeamAgentTemplateResponse> = {},
): Schemas.TeamAgentTemplateResponse {
	return {
		slug,
		name,
		role: 'Ingénieur',
		description: `Description ${name}`,
		instructions: `Tu es l'agent ${name}.`,
		skills: [],
		suggested_model: 'claude-sonnet-5-5',
		hue: 150,
		...extra,
	}
}

export const AUDIT_TESTS = agentTemplate('audit-tests', 'Audit des tests', {
	description: 'Repère les tests manquants.',
	instructions: "Tu es l'agent d'audit des tests de l'équipe.",
	skills: ['tests-rust', 'gherkin'],
	hue: 150,
})

export const SECURITE = agentTemplate('securite', 'Sécurité', {
	role: 'Sécurité',
	suggested_model: 'claude-opus-5',
	hue: 0,
})

export const TEMPLATES = { items: [AUDIT_TESTS, SECURITE] }
