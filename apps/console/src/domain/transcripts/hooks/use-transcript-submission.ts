import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { tanstackApi } from '#/api'
import { useIdempotentMutation } from '#/api/idempotency'
import { useAccessToken } from '#/domain/identity/hooks/use-access-token'
import { isRunActive } from '#/domain/transcripts/model'

export const RUN_POLL_MS = 2000

export function useSubmitTranscript() {
	return useIdempotentMutation(
		tanstackApi.mutation('post', '/api/v1/transcripts').mutationOptions,
	)
}

export function useTranscriptRun(runId: string | null) {
	const accessToken = useAccessToken()
	return useQuery({
		...tanstackApi.get('/api/v1/runs/{run_id}', {
			path: { run_id: runId ?? '' },
		}).queryOptions,
		enabled: Boolean(accessToken) && runId !== null,
		refetchInterval: (query) => {
			const status = query.state.data?.status
			return status && !isRunActive(status) ? false : RUN_POLL_MS
		},
	})
}

export function useProposedCards(enabled: boolean) {
	const accessToken = useAccessToken()
	return useQuery({
		...tanstackApi.get('/api/v1/cards', { query: { column: 'proposed' } })
			.queryOptions,
		enabled: Boolean(accessToken) && enabled,
	})
}

export function useMoveCard() {
	const client = useQueryClient()
	const refresh = () =>
		client.invalidateQueries({
			predicate: (query) => {
				const [key] = query.queryKey as [{ _id?: string }?]
				return key?._id === '/api/v1/cards'
			},
		})
	return useMutation({
		...tanstackApi.mutation('post', '/api/v1/cards/{card_id}/move')
			.mutationOptions,
		onSuccess: refresh,
		onError: refresh,
	})
}
