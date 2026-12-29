import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { tanstackApi } from '#/api'
import { useIdempotentMutation } from '#/api/idempotency'
import { isConversationQuery } from '#/domain/chat/hooks/conversation-queries'
import { useAccessToken } from '#/domain/identity/hooks/use-access-token'

export function useConversations() {
	const accessToken = useAccessToken()
	return useQuery({
		...tanstackApi.get('/api/v1/conversations').queryOptions,
		enabled: Boolean(accessToken),
	})
}

export function useConversation(id: string) {
	const accessToken = useAccessToken()
	return useQuery({
		...tanstackApi.get('/api/v1/conversations/{id}', { path: { id } })
			.queryOptions,
		enabled: Boolean(accessToken),
	})
}

export function useCreateConversation() {
	const client = useQueryClient()
	return useIdempotentMutation({
		...tanstackApi.mutation('post', '/api/v1/conversations').mutationOptions,
		onSuccess: () =>
			client.invalidateQueries({
				predicate: (query) => isConversationQuery(query.queryKey),
			}),
	})
}

export function useUpdateConversation() {
	const client = useQueryClient()
	return useMutation({
		...tanstackApi.mutation('patch', '/api/v1/conversations/{id}')
			.mutationOptions,
		onSuccess: () =>
			client.invalidateQueries({
				predicate: (query) => isConversationQuery(query.queryKey),
			}),
	})
}
