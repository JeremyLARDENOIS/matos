import {
	AUDIO_EXTENSIONS,
	isAudioFile,
} from '#/domain/transcripts/transcript-import'
import { isApiRequestError } from '#/lib/api-error'
import { formatMebibytes } from '#/lib/format'

export const MAX_ATTACHMENTS = 5

const PDF = 'application/pdf'

const VIDEO = ['video/mp4', 'video/webm']

const READABLE = [PDF, ...AUDIO_EXTENSIONS, '.mp4'].join(',')

/** Les fichiers qu'une zone de saisie accepte : tout, ou ceux dont Matos tire un texte. */
export type FileKind = 'any' | 'readable'

export const ACCEPT: Record<FileKind, string> = {
	any: `${READABLE},image/png,image/jpeg,image/webp`,
	readable: READABLE,
}

export function isReadable(file: File): boolean {
	return (
		isPdf(file.type) ||
		file.name.toLowerCase().endsWith('.pdf') ||
		file.name.toLowerCase().endsWith('.mp4') ||
		isAudio(file.type) ||
		isVideo(file.type) ||
		isAudioFile(file.name)
	)
}

export function isPdf(mediaType: string): boolean {
	return mediaType === PDF
}

export function isAudio(mediaType: string): boolean {
	return mediaType.startsWith('audio/')
}

export function isVideo(mediaType: string): boolean {
	return VIDEO.includes(mediaType)
}

const MIB = 1024 * 1024

export function isImage(mediaType: string): boolean {
	return mediaType.startsWith('image/')
}

export function formatSize(bytes: number): string {
	const mib = bytes / MIB
	const rounded = mib < 10 ? Math.round(mib * 10) / 10 : Math.round(mib)
	return formatMebibytes(rounded)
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
			return 'Format non pris en charge : PDF, PNG, JPEG, WebP, MP3, M4A, WAV, OGG, AAC, MP4 ou WebM.'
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
