import { useCallback, useEffect, useRef, useState } from 'react'
import { useAttachmentLimit } from '#/domain/organization/hooks/use-attachment-limit'
import {
	isTooLarge,
	MAX_ATTACHMENTS,
	uploadErrorMessage,
} from '#/domain/tasks/attachments'
import {
	deleteAttachment,
	uploadAttachment,
} from '#/domain/tasks/hooks/use-attachment-api'
import { ApiRequestError } from '#/lib/api-error'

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

function previewOf(file: File): string | null {
	return file.type.startsWith('image/') ? URL.createObjectURL(file) : null
}

export function useAttachmentDrafts() {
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
			setNotice(files.length > room ? NOTICE : null)
			const accepted = files.slice(0, Math.max(room, 0))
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
						if (!patch(draft.key, { status: 'ready', id: stored.id })) {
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
		[patch],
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

	return {
		drafts: shown,
		ids: drafts.flatMap((draft) =>
			draft.status === 'ready' && draft.id ? [draft.id] : [],
		),
		pending: drafts.some((draft) => draft.status === 'uploading'),
		notice,
		add,
		remove,
		reset,
	}
}
