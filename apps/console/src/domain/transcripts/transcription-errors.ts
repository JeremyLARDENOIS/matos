import { isApiRequestError } from '#/lib/api-error'

export const TRANSCRIBER_MISSING_MESSAGE =
	'Aucun transcripteur n’est configuré : assigne le rôle Transcripteur dans Paramètres › Modèles.'

export function transcriptionErrorMessage(error: unknown): string {
	if (!isApiRequestError(error)) {
		return 'Impossible de joindre l’API pour transcrire ce fichier.'
	}
	if (error.code === 'transcriber_not_configured') {
		return TRANSCRIBER_MISSING_MESSAGE
	}
	switch (error.status) {
		case 413:
			return 'Le fichier dépasse 25 Mo.'
		case 415:
			return 'Format audio non pris en charge : utilise un fichier .mp3, .m4a, .wav, .webm, .ogg ou .aac.'
		case 503:
			return 'Le service de transcription est occupé : réessaie dans un instant.'
		case 502:
			return `Le fournisseur n’a pas pu transcrire ce fichier : ${error.message}`
		default:
			return error.message
	}
}
