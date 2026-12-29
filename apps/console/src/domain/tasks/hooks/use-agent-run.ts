import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useCallback } from 'react'
import { tanstackApi } from '#/api'
import { useIdempotentMutation } from '#/api/idempotency'
import { useAccessToken } from '#/domain/identity/hooks/use-access-token'
import { isActiveRun, RUN_POLL_MS } from '#/domain/tasks/run-agent'

export function useRunCardAgent() {
	return useIdempotentMutation(
		tanstackApi.mutation('post', '/api/v1/cards/{card_id}/agent-runs')
			.mutationOptions,
	)
}

/** Relance l'agent sur sa pull request avec le journal des checks en échec. */
export function useFixCardCi() {
	return useMutation(
		tanstackApi.mutation('post', '/api/v1/cards/{card_id}/fix-ci')
			.mutationOptions,
	)
}

/** Arrête le run en cours et relance l'agent sur le fil, réponses en file comprises. */
export function useInterruptCard() {
	return useMutation(
		tanstackApi.mutation('post', '/api/v1/cards/{card_id}/interrupt')
			.mutationOptions,
	)
}

/** Remplace l'agent choisi par le routage : arrête son run et lance celui choisi. */
export function useChangeCardAgent() {
	return useMutation(
		tanstackApi.mutation('post', '/api/v1/cards/{card_id}/routing/change')
			.mutationOptions,
	)
}

export function useRunPolling(runId: string | null, poll = true) {
	const accessToken = useAccessToken()
	return useQuery({
		...tanstackApi.get('/api/v1/runs/{run_id}', {
			path: { run_id: runId ?? '' },
		}).queryOptions,
		enabled: Boolean(accessToken) && runId !== null,
		refetchInterval: (query) => {
			const status = query.state.data?.status
			if (!poll) return false
			return status && !isActiveRun(status) ? false : RUN_POLL_MS
		},
	})
}

/** `live` refetches while the run goes, to show the tool it is calling. */
export function useRunTimeline(
	runId: string | null,
	enabled: boolean,
	live = false,
	poll = true,
) {
	const accessToken = useAccessToken()
	return useQuery({
		...tanstackApi.get('/api/v1/runs/{run_id}/timeline', {
			path: { run_id: runId ?? '' },
		}).queryOptions,
		enabled: Boolean(accessToken) && runId !== null && enabled,
		refetchInterval: live && poll ? RUN_POLL_MS : false,
	})
}

export function useRefreshCard() {
	const client = useQueryClient()
	return useCallback(
		() =>
			client.invalidateQueries({
				predicate: (query) => {
					const [key] = query.queryKey as [{ _id?: string }?]
					return key?._id?.startsWith('/api/v1/cards') ?? false
				},
			}),
		[client],
	)
}
