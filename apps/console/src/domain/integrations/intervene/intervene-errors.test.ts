import { describe, expect, it } from 'vitest'
import { interveneErrorMessage } from '#/domain/integrations/intervene/intervene-errors'
import { ApiRequestError } from '#/lib/api-error'

describe('interveneErrorMessage', () => {
	it('maps each refusal code to French', () => {
		const cases: Array<[string, string]> = [
			['card_without_client', 'Rattachez d’abord la tâche à un client.'],
			[
				'no_instance_granted',
				'Choisissez au moins une instance, en lecture ou en écriture.',
			],
			[
				'instance_of_another_client',
				'Une instance choisie n’appartient pas au client de la tâche.',
			],
			[
				'instance_archived',
				'Une instance choisie a été archivée. Fermez puis rouvrez la fenêtre pour actualiser la liste.',
			],
			[
				'production_write_not_confirmed',
				'Cochez l’autorisation d’écriture en production.',
			],
			['instructions_too_long', 'Les instructions dépassent 4 000 caractères.'],
		]
		for (const [code, message] of cases) {
			expect(
				interveneErrorMessage(new ApiRequestError(422, code, 'english')),
			).toBe(message)
		}
	})

	it('maps any other 422', () => {
		const message =
			'La demande est invalide : vérifiez les instances et les instructions.'
		expect(
			interveneErrorMessage(new ApiRequestError(422, 'invalid', 'bad')),
		).toBe(message)
		expect(
			interveneErrorMessage(new ApiRequestError(422, 'something_new', 'bad')),
		).toBe(message)
	})

	it('maps a 409 to the stale task message', () => {
		expect(
			interveneErrorMessage(
				new ApiRequestError(409, 'conflict', 'version mismatch'),
			),
		).toContain('La tâche a changé')
	})

	it('maps 403 and unknown failures', () => {
		expect(
			interveneErrorMessage(new ApiRequestError(403, 'forbidden', 'no')),
		).toContain('pas le droit')
		expect(interveneErrorMessage(new Error('boom'))).toBe(
			'Impossible de confier la tâche.',
		)
		expect(interveneErrorMessage(null)).toBeUndefined()
	})
})
