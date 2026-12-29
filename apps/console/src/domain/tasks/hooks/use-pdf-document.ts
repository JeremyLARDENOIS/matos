import { useEffect, useState } from 'react'
import { fetchAttachmentBlob } from '#/domain/tasks/hooks/use-attachment-api'
import type { PdfDocument } from '#/lib/pdf-document'

export type PdfState =
	| { status: 'loading' }
	| { status: 'failed' }
	| { status: 'ready'; pdf: PdfDocument }

async function load(id: string): Promise<PdfDocument> {
	const [blob, { openPdf }] = await Promise.all([
		fetchAttachmentBlob(id),
		import('#/lib/pdf-document'),
	])
	return openPdf(await blob.arrayBuffer())
}

export function usePdfDocument(id: string): PdfState {
	const [state, setState] = useState<PdfState>({ status: 'loading' })
	useEffect(() => {
		let left = false
		let opened: PdfDocument | undefined
		setState({ status: 'loading' })
		load(id)
			.then((pdf) => {
				if (left) return pdf.close()
				opened = pdf
				setState({ status: 'ready', pdf })
			})
			.catch(() => {
				if (!left) setState({ status: 'failed' })
			})
		return () => {
			left = true
			opened?.close()
		}
	}, [id])
	return state
}
