import { useEffect, useState } from 'react'
import { fetchAttachmentBlob } from '#/domain/tasks/hooks/use-attachment-api'

export type BlobUrl =
	| { status: 'loading' }
	| { status: 'failed' }
	| { status: 'ready'; url: string }

export function useAttachmentBlobUrl(id: string, enabled: boolean): BlobUrl {
	const [state, setState] = useState<BlobUrl>({ status: 'loading' })
	useEffect(() => {
		if (!enabled) return
		let cancelled = false
		let url: string | null = null
		setState({ status: 'loading' })
		fetchAttachmentBlob(id)
			.then((blob) => {
				if (cancelled) return
				url = URL.createObjectURL(blob)
				setState({ status: 'ready', url })
			})
			.catch(() => {
				if (!cancelled) setState({ status: 'failed' })
			})
		return () => {
			cancelled = true
			if (url) URL.revokeObjectURL(url)
		}
	}, [id, enabled])
	return state
}
