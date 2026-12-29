import { useCallback, useEffect, useRef, useState } from 'react'
import type { Schemas } from '#/api/api.client'
import { useAttachmentLimit } from '#/domain/organization/hooks/use-attachment-limit'
import {
	type FileKind,
	isReadable,
	isTooLarge,
	MAX_ATTACHMENTS,
	uploadErrorMessage,
} from '#/domain/tasks/attachments'
import {
	deleteAttachment,
	uploadAttachment,
} from '#/domain/tasks/hooks/use-attachment-api'
import { ApiRequestError } from '#/lib/api-error'

/** Ce qu'il faut d'un fichier envoyé pour l'afficher sous un message. */
export type MessageFile = Pick<
	Schemas.AttachmentResponse,
	'id' | 'name' | 'media_type'
>

export interface AttachmentDraft {
	key: string
	name: string
	mediaType: string
	preview: string | null
	status: 'uploading' | 'ready' | 'failed'
	id?: string
	tooLarge?: boolean
	message?: string
}

const NOTICE = `${MAX_ATTACHMENTS} pièces jointes au plus par message.`
const READABLE_NOTICE =
	'Une conversation accepte les PDF, les fichiers audio et les vidéos MP4 ou WebM.'

function previewOf(file: File): string | null {
	return file.type.startsWith('image/') ? URL.createObjectURL(file) : null
}

export function useAttachmentDrafts(kind: FileKind = 'any') {
	const [drafts, setDrafts] = useState<AttachmentDraft[]>([])
	const [notice, setNotice] = useState<string | null>(null)
	const live = useRef(new Map<string, AttachmentDraft>())
	const sequence = useRef(0)
	const limit = useAttachmentLimit(drafts.some((draft) => draft.tooLarge))

	const patch = useCallback((key: string, change: Partial<AttachmentDraft>) => {
		const current = live.current.get(key)
		if (!current) return false
		live.current.set(key, { ...current, ...change })
		setDrafts((all) =>
			all.map((draft) => (draft.key === key ? { ...draft, ...change } : draft)),
		)
		return true
	}, [])

	const add = useCallback(
		(files: ReadonlyArray<File>) => {
			const room = MAX_ATTACHMENTS - live.current.size
			const readable = kind === 'readable' ? files.filter(isReadable) : files
			setNotice(
				readable.length < files.length
					? READABLE_NOTICE
					: files.length > room
						? NOTICE
						: null,
			)
			const accepted = readable.slice(0, Math.max(room, 0))
			const created: AttachmentDraft[] = accepted.map((file) => ({
				key: `draft-${++sequence.current}`,
				name: file.name,
				mediaType: file.type,
				preview: previewOf(file),
				status: 'uploading',
			}))
			for (const draft of created) live.current.set(draft.key, draft)
			setDrafts((all) => [...all, ...created])
			created.forEach((draft, index) => {
				const file = accepted[index]
				if (!file) return
				uploadAttachment(file)
					.then((stored) => {
						const ready = {
							status: 'ready',
							id: stored.id,
							mediaType: stored.media_type,
						} as const
						if (!patch(draft.key, ready)) {
							void deleteAttachment(stored.id).catch(() => undefined)
						}
					})
					.catch((error: unknown) => {
						patch(draft.key, {
							status: 'failed',
							tooLarge: isTooLarge(error),
							message: uploadErrorMessage(error, undefined),
						})
					})
			})
		},
		[patch, kind],
	)

	const remove = useCallback((key: string) => {
		const draft = live.current.get(key)
		if (!draft) return
		live.current.delete(key)
		if (draft.preview) URL.revokeObjectURL(draft.preview)
		if (draft.id) void deleteAttachment(draft.id).catch(() => undefined)
		setNotice(null)
		setDrafts((all) => all.filter((item) => item.key !== key))
	}, [])

	const reset = useCallback(() => {
		for (const draft of live.current.values()) {
			if (draft.preview) URL.revokeObjectURL(draft.preview)
		}
		live.current.clear()
		setNotice(null)
		setDrafts([])
	}, [])

	useEffect(
		() => () => {
			for (const draft of live.current.values()) {
				if (draft.preview) URL.revokeObjectURL(draft.preview)
			}
		},
		[],
	)

	const shown = drafts.map((draft) =>
		draft.tooLarge
			? {
					...draft,
					message: uploadErrorMessage(
						new ApiRequestError(413, 'attachment_too_large', ''),
						limit.data?.max_bytes,
					),
				}
			: draft,
	)

	const ready: MessageFile[] = drafts.flatMap((draft) =>
		draft.status === 'ready' && draft.id
			? [{ id: draft.id, name: draft.name, media_type: draft.mediaType }]
			: [],
	)

	return {
		drafts: shown,
		ids: ready.map((file) => file.id),
		ready,
		pending: drafts.some((draft) => draft.status === 'uploading'),
		notice,
		add,
		remove,
		reset,
	}
}
