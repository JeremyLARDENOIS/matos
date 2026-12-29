import { api } from '#/api'
import type { Schemas } from '#/api/api.client'
import { IDEMPOTENCY_HEADER } from '#/api/idempotency'

export function uploadAttachment(
	file: File,
): Promise<Schemas.AttachmentResponse> {
	const form = new FormData()
	form.append('file', file)
	return api.post('/api/v1/attachments', {
		body: form as unknown as Schemas.UploadAttachmentRequest,
		header: { [IDEMPOTENCY_HEADER]: crypto.randomUUID() },
	} as { body: Schemas.UploadAttachmentRequest })
}

export async function deleteAttachment(id: string): Promise<void> {
	await api.delete('/api/v1/attachments/{attachment_id}', {
		path: { attachment_id: id },
	})
}

export async function fetchAttachmentBlob(id: string): Promise<Blob> {
	const response = (await api.get(
		'/api/v1/attachments/{attachment_id}/content',
		{ path: { attachment_id: id }, withResponse: true },
	)) as unknown as Response
	return response.blob()
}
