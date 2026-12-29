import { api } from '#/api'
import type { Schemas } from '#/api/api.client'
import { authHeaders, toApiError } from '#/api/api.fetch'
import { readTurnEvents, type TurnEvent } from '#/domain/chat/turn-events'
import type { MessageFile } from '#/domain/tasks/hooks/use-attachment-drafts'

export function messagesPath(conversationId: string): string {
	return `/api/v1/conversations/${encodeURIComponent(conversationId)}/messages`
}

export interface SentMessage {
	text: string
	files: ReadonlyArray<MessageFile>
}

function bodyOf(
	message: SentMessage | undefined,
): Partial<Schemas.SendMessageRequest> {
	if (message === undefined) return {}
	const { text, files } = message
	return files.length === 0
		? { message: text }
		: { message: text, attachment_ids: files.map((file) => file.id) }
}

export async function streamTurn(
	conversationId: string,
	message: SentMessage | undefined,
	signal: AbortSignal,
): Promise<AsyncGenerator<TurnEvent>> {
	const headers = authHeaders()
	headers.set('Content-Type', 'application/json')
	headers.set('Accept', 'text/event-stream')
	const response = await fetch(
		`${api.baseUrl}${messagesPath(conversationId)}`,
		{
			method: 'POST',
			headers,
			body: JSON.stringify(bodyOf(message)),
			signal,
		},
	)
	if (!response.ok) throw await toApiError(response)
	if (response.body === null) {
		throw new Error('La réponse du Capitaine est vide.')
	}
	return readTurnEvents(response.body)
}
