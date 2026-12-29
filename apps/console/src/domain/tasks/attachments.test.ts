import { describe, expect, it } from 'vitest'
import {
	deleteTaskMessage,
	formatSize,
	isImage,
	uploadErrorMessage,
} from '#/domain/tasks/attachments'
import { ApiRequestError } from '#/lib/api-error'

const MIB = 1024 * 1024

describe('uploadErrorMessage', () => {
	it('names the limit when the file is too large', () => {
		const error = new ApiRequestError(413, 'attachment_too_large', 'x')
		expect(uploadErrorMessage(error, 10 * MIB)).toBe(
			'Fichier trop volumineux : 10 Mio au maximum.',
		)
	})

	it('still explains a too large file without the limit', () => {
		const error = new ApiRequestError(413, 'attachment_too_large', 'x')
		expect(uploadErrorMessage(error, undefined)).toBe(
			'Fichier trop volumineux.',
		)
	})

	it('lists the accepted formats for an unsupported type', () => {
		const error = new ApiRequestError(415, 'attachment_type_unsupported', 'x')
		expect(uploadErrorMessage(error, undefined)).toBe(
			'Format non pris en charge : PDF, PNG, JPEG, WebP, MP3, M4A, WAV, OGG, AAC, MP4 ou WebM.',
		)
	})

	it('falls back on a generic message', () => {
		expect(uploadErrorMessage(new Error('boom'), undefined)).toBe(
			"L'envoi du fichier a échoué.",
		)
	})
})

describe('formatSize', () => {
	it('prints mebibytes, with a decimal below ten', () => {
		expect(formatSize(10 * MIB)).toBe('10 Mio')
		expect(formatSize(1.5 * MIB)).toBe('1,5 Mio')
	})
})

describe('isImage', () => {
	it('tells images from documents', () => {
		expect(isImage('image/png')).toBe(true)
		expect(isImage('application/pdf')).toBe(false)
	})
})

describe('deleteTaskMessage', () => {
	it('asks to stop the run first on a conflict', () => {
		expect(deleteTaskMessage(new ApiRequestError(409, 'conflict', 'x'))).toBe(
			'Un run est en cours : arrête-le avant de supprimer la tâche.',
		)
	})
})
