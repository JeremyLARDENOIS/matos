import { isApiRequestError } from '#/lib/api-error'

export const MAX_ATTACHMENTS = 5

export const ACCEPT = 'application/pdf,image/png,image/jpeg,image/webp'

const MIB = 1024 * 1024

export function isImage(mediaType: string): boolean {
	return mediaType.startsWith('image/')
}

export function formatSize(bytes: number): string {
	const mib = bytes / MIB
	const rounded = mib < 10 ? Math.round(mib * 10) / 10 : Math.round(mib)
	return `${rounded.toLocaleString('fr-FR')} Mio`
}

export function uploadErrorMessage(
	error: unknown,
	maxBytes: number | undefined,
): string {
	if (isApiRequestError(error)) {
		if (error.status === 413 || error.code === 'attachment_too_large') {
			return maxBytes === undefined
				? 'Fichier trop volumineux.'
				: `Fichier trop volumineux : ${formatSize(maxBytes)} au maximum.`
		}
		if (error.status === 415 || error.code === 'attachment_type_unsupported') {
			return 'Format non pris en charge : PDF, PNG, JPEG ou WebP.'
		}
	}
	return "L'envoi du fichier a échoué."
}

export function isTooLarge(error: unknown): boolean {
	return (
		isApiRequestError(error) &&
		(error.status === 413 || error.code === 'attachment_too_large')
	)
}

export function deleteTaskMessage(error: unknown): string {
	const status = (error as { status?: number } | null)?.status
	if (status === 409) {
		return 'Un run est en cours : arrête-le avant de supprimer la tâche.'
	}
	if (status === 403) return "Tu n'as pas le droit de supprimer cette tâche."
	if (status === 404) return 'Cette tâche a déjà été supprimée.'
	return 'La suppression a échoué. Réessaie.'
}
