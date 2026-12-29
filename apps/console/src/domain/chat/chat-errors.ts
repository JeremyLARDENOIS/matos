import { isApiRequestError } from '#/lib/api-error'

export const CAPTAIN_MISSING_MESSAGE =
	'Aucun modèle ne sert le Capitaine : choisissez-en un dans Paramètres › Modèles.'

export const CAPTAIN_TOKEN_MESSAGE =
	'Le Capitaine ne peut pas utiliser un jeton Claude Code : ajoute une clé API Anthropic, ou choisis le modèle d’un autre fournisseur, dans Paramètres › Modèles.'

export const CAPTAIN_ACCOUNT_MESSAGE =
	'Le compte choisi pour le Capitaine n’est plus utilisable : il est supprimé, désactivé, ou personnel à une autre personne. Choisis-en un autre dans Paramètres › Modèles.'

const UNAVAILABLE: Readonly<Record<string, string>> = {
	rate_limited:
		'Le fournisseur du modèle a refusé l’appel : trop de demandes, ou quota épuisé. Réessaie dans quelques minutes, ou choisis un autre modèle dans Paramètres › Modèles.',
	overloaded:
		'Le fournisseur du modèle est surchargé : réessaie dans quelques minutes.',
	unauthorized:
		'Le fournisseur du modèle a refusé la clé : vérifie-la dans Paramètres › Modèles.',
	upstream:
		'Le fournisseur du modèle est en panne ou n’a pas répondu : réessaie dans quelques minutes.',
}

function providerFailure(message: string): string {
	const reason = message.replace(/^unavailable: /, '')
	return UNAVAILABLE[reason] ?? `Le modèle n’a pas pu répondre : ${message}`
}

export const CONVERSATION_FULL_MESSAGE =
	'Cette conversation a atteint sa limite : ouvrez-en une nouvelle.'

export function chatErrorMessage(error: unknown): string {
	if (!isApiRequestError(error)) {
		return 'Impossible de joindre l’API pour parler au Capitaine.'
	}
	switch (error.code) {
		case 'turn_in_progress':
			return 'Le Capitaine répond déjà dans cette conversation : attendez la fin de sa réponse.'
		case 'conversation_full':
			return CONVERSATION_FULL_MESSAGE
		case 'captain_not_configured':
			return CAPTAIN_MISSING_MESSAGE
		case 'captain_needs_api_key':
			return CAPTAIN_TOKEN_MESSAGE
		case 'captain_account_unusable':
			return CAPTAIN_ACCOUNT_MESSAGE
		case 'captain_unavailable':
			return 'Le Capitaine ne peut pas agir pour vous : l’échange de jeton avec FerrisKey n’est pas configuré ou a été refusé.'
		case 'provider_error':
			return providerFailure(error.message)
		default:
			break
	}
	if (error.status === 403) {
		return 'Les agents ne peuvent pas utiliser le chat.'
	}
	if (error.status === 404) return 'Cette conversation est introuvable.'
	if (error.status === 422) {
		return 'Message refusé : il est vide, trop long, ou la conversation est archivée. Corrigez-le ou ouvrez une nouvelle conversation.'
	}
	return error.message
}

export function streamErrorMessage(code: string, message: string): string {
	if (code === 'provider_error') {
		return providerFailure(message)
	}
	if (code === 'budget_spent') {
		return 'Le budget est dépensé : augmentez-le ou attendez le prochain cycle avant de relancer le Capitaine.'
	}
	if (code === 'turn_timeout') {
		return 'Le Capitaine a mis trop de temps à répondre : renvoyez votre message.'
	}
	if (code === 'storage_failed') {
		return 'La réponse n’a pas pu être enregistrée.'
	}
	return message || 'Le Capitaine a rencontré une erreur.'
}
