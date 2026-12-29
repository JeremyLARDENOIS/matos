import { describe, expect, it } from 'vitest'
import type { Schemas } from '#/api/api.client'
import {
	AUTO,
	changeAgentError,
	initialChoice,
	routingLine,
} from '#/domain/tasks/routing'

const agent = (id: string, generalist = false, paused = false) => ({
	id,
	generalist,
	paused,
})

const routing = (
	over: Partial<Schemas.RoutingResponse> = {},
): Schemas.RoutingResponse => ({
	agent_id: 'rust',
	reason: 'Allocations du parser.',
	fallback: null,
	router_model: 'claude-haiku-5-5',
	cost_micros: 1100,
	created_at: '2026-12-20T10:00:00Z',
	...over,
})

const names: Record<string, string> = {
	rust: 'Optimisation mémoire Rust',
	devops: 'DevOps',
	gen: 'Généraliste',
}
const nameOf = (id: string) => names[id] ?? id

describe('initialChoice', () => {
	it('is Automatique from two usable specialized agents, the Généraliste aside', () => {
		expect(
			initialChoice(
				[agent('gen', true), agent('rust'), agent('devops')],
				undefined,
				'rust',
			),
		).toBe(AUTO)
	})

	it('keeps the single usable agent, a paused one does not count', () => {
		expect(
			initialChoice(
				[agent('gen', true), agent('rust'), agent('devops', false, true)],
				undefined,
				undefined,
			),
		).toBe('rust')
	})

	it('prefers the agent the page asks for, then the default agent', () => {
		expect(
			initialChoice([agent('rust'), agent('devops')], 'devops', undefined),
		).toBe('devops')
		expect(initialChoice([agent('gen', true)], undefined, 'gen')).toBe('gen')
		expect(initialChoice([agent('gen', true)], undefined, undefined)).toBe('')
	})
})

describe('routingLine', () => {
	it('names the chosen agent with the reason', () => {
		expect(routingLine(routing(), nameOf)).toEqual({
			agentId: 'rust',
			detail: 'Allocations du parser.',
		})
	})

	it('gives the cause of a fallback', () => {
		expect(
			routingLine(
				routing({ agent_id: 'gen', reason: null, fallback: 'no_router' }),
				nameOf,
			),
		).toEqual({
			agentId: 'gen',
			detail: "aucun modèle n'est choisi pour le Routeur",
		})
	})

	it('follows the member once they changed the agent', () => {
		expect(
			routingLine(routing({ changed_to_agent_id: 'devops' }), nameOf),
		).toEqual({
			agentId: 'devops',
			detail: 'le routage avait proposé Optimisation mémoire Rust',
		})
	})
})

describe('changeAgentError', () => {
	it('explains a refusal', () => {
		expect(changeAgentError({ status: 403 })).toMatch(/admin/)
		expect(changeAgentError({ status: 422, code: 'agent_paused' })).toBe(
			'Cet agent est en pause.',
		)
		expect(changeAgentError(null)).toMatch(/Réessaie/)
	})
})
