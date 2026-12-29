import { isApiRequestError } from '#/lib/api-error'

export const READER_MISSING_MESSAGE =
	'Aucun lecteur de PDF n’est configuré : assigne le rôle Lecteur dans Paramètres › Modèles.'

export function documentErrorMessage(error: unknown): string {
	if (!isApiRequestError(error)) {
		return 'Impossible de joindre l’API pour lire ce PDF.'
	}
	if (error.code === 'reader_not_configured') {
		return READER_MISSING_MESSAGE
	}
	switch (error.status) {
		case 413:
			return 'Le fichier dépasse 25 Mo.'
		case 415:
			return 'Ce fichier n’est pas un PDF valide.'
		case 503:
			return 'Le lecteur de PDF est occupé : réessaie dans un instant.'
		default:
			return error.message
	}
}
