import {
	type QueryClient,
	useMutation,
	useQuery,
	useQueryClient,
} from '@tanstack/react-query'
import { tanstackApi } from '#/api'
import { useAccessToken } from '#/domain/identity/hooks/use-access-token'
import { cardDetailFilters } from '#/domain/tasks/hooks/use-comment-thread'

const NOTES_ID = '/api/v1/cards/{card_id}/diff-notes'

function invalidateNotes(client: QueryClient, cardId: string) {
	return client.invalidateQueries({
		predicate: (query) => {
			const head: unknown = query.queryKey[0]
			if (typeof head !== 'object' || head === null) return false
			const { _id: id, path } = head as {
				_id?: string
				path?: { card_id?: string }
			}
			return id === NOTES_ID && path?.card_id === cardId
		},
	})
}

/** Les notes envoyées et résolues de la carte, et les brouillons de la personne. */
export function useDiffNotes(cardId: string | null) {
	const accessToken = useAccessToken()
	return useQuery({
		...tanstackApi.get('/api/v1/cards/{card_id}/diff-notes', {
			path: { card_id: cardId ?? '' },
			query: {},
		}).queryOptions,
		enabled: Boolean(accessToken) && cardId !== null,
	})
}

export function useCreateDiffNote(cardId: string) {
	const client = useQueryClient()
	return useMutation({
		...tanstackApi.mutation('post', '/api/v1/cards/{card_id}/diff-notes')
			.mutationOptions,
		onSuccess: () => invalidateNotes(client, cardId),
	})
}

export function usePatchDiffNote(cardId: string) {
	const client = useQueryClient()
	return useMutation({
		...tanstackApi.mutation(
			'patch',
			'/api/v1/cards/{card_id}/diff-notes/{note_id}',
		).mutationOptions,
		onSuccess: () => invalidateNotes(client, cardId),
	})
}

export function useDeleteDiffNote(cardId: string) {
	const client = useQueryClient()
	return useMutation({
		...tanstackApi.mutation(
			'delete',
			'/api/v1/cards/{card_id}/diff-notes/{note_id}',
		).mutationOptions,
		onSuccess: () => invalidateNotes(client, cardId),
	})
}

/** Envoie tous les brouillons en un seul message à l'agent de la carte. */
export function useSendDiffNotes(cardId: string) {
	const client = useQueryClient()
	return useMutation({
		...tanstackApi.mutation('post', '/api/v1/cards/{card_id}/diff-notes/send')
			.mutationOptions,
		onSuccess: () =>
			Promise.all([
				invalidateNotes(client, cardId),
				client.invalidateQueries(cardDetailFilters(cardId)),
			]),
	})
}
