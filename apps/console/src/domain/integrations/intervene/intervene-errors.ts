import { hasErrorKey, isApiRequestError } from '#/lib/api-error'

const REFUSALS: ReadonlyArray<readonly [string, string]> = [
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

export function interveneErrorMessage(error: unknown): string | undefined {
	if (!error) return undefined
	for (const [code, message] of REFUSALS) {
		if (hasErrorKey(error, code)) return message
	}
	if (isApiRequestError(error) && error.status === 422) {
		return 'La demande est invalide : vérifiez les instances et les instructions.'
	}
	return executionErrorMessage(error)
}

const CONFLICT_MESSAGE =
	'La tâche a changé depuis son affichage. Elle vient d’être rechargée, réessayez.'

function executionErrorMessage(error: unknown): string {
	if (isApiRequestError(error)) {
		if (error.status === 409) return CONFLICT_MESSAGE
		if (error.status === 403) {
			return 'Vous n’avez pas le droit de confier cette tâche.'
		}
		if (error.status === 404) return 'Cette tâche n’existe plus.'
		return error.message || 'Impossible de confier la tâche.'
	}
	return 'Impossible de confier la tâche.'
}
