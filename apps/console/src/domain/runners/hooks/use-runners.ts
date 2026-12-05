import { useQuery } from '@tanstack/react-query'
import { tanstackApi } from '#/api'
import { useAccessToken } from '#/domain/identity/hooks/use-access-token'

/** Un runner s'annonce toutes les 30 s environ : son état change vite. */
export const RUNNERS_REFETCH_MS = 30_000

export function useRunners(enabled = true) {
	const accessToken = useAccessToken()
	return useQuery({
		...tanstackApi.get('/api/v1/runners').queryOptions,
		enabled: enabled && Boolean(accessToken),
		refetchInterval: RUNNERS_REFETCH_MS,
	})
}
