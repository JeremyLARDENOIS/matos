import type { AgentBundle } from '#/domain/agent-team/agent-bundle'

export function agentBundle(change: Partial<AgentBundle> = {}): AgentBundle {
	return {
		format: 'matos.agent',
		version: 1,
		agent: {
			slug: 'leads',
			name: 'Qualification de leads',
			role: 'Qualification',
			description: 'Trie les domaines.',
			model: 'claude-haiku-5-5',
			hue: 210,
			instructions: 'Tu tries.',
			settings: { webAccess: true },
		},
		skills: [
			{
				slug: 'iam',
				name: 'Repérer un IAM',
				description: '',
				content: 'Cherche le SSO.',
			},
		],
		connectors: ['odoo'],
		repositories: ['acme/web'],
		...change,
	}
}
