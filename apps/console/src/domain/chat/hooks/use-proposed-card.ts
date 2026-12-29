import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { tanstackApi } from '#/api'
import { useAccessToken } from '#/domain/identity/hooks/use-access-token'

const CARDS_PATH = '/api/v1/cards'

export function useProposedCard(cardId: string) {
	const accessToken = useAccessToken()
	return useQuery({
		...tanstackApi.get('/api/v1/cards/{card_id}', {
			path: { card_id: cardId },
		}).queryOptions,
		enabled: Boolean(accessToken),
	})
}

export function useMoveProposedCard() {
	const client = useQueryClient()
	return useMutation({
		...tanstackApi.mutation('post', '/api/v1/cards/{card_id}/move')
			.mutationOptions,
		onSuccess: () =>
			client.invalidateQueries({
				predicate: (query) => {
					const [key] = query.queryKey as [{ _id?: string }?]
					return key?._id?.startsWith(CARDS_PATH) === true
				},
			}),
	})
}
