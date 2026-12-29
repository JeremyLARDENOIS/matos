import { useQuery } from '@tanstack/react-query'
import { tanstackApi } from '#/api'
import { useAccessToken } from '#/domain/identity/hooks/use-access-token'

export function useRunCheckpoints(runId: string, enabled: boolean) {
	const accessToken = useAccessToken()
	return useQuery({
		...tanstackApi.get('/api/v1/runs/{run_id}/checkpoints', {
			path: { run_id: runId },
		}).queryOptions,
		enabled: Boolean(accessToken) && enabled,
	})
}

export function useRunCheckpoint(runId: string, seq: number | null) {
	const accessToken = useAccessToken()
	return useQuery({
		...tanstackApi.get('/api/v1/runs/{run_id}/checkpoints/{seq}', {
			path: { run_id: runId, seq: seq ?? 0 },
		}).queryOptions,
		enabled: Boolean(accessToken) && seq !== null,
	})
}
