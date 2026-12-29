import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { tanstackApi } from '#/api'
import { useAccessToken } from '#/domain/identity/hooks/use-access-token'

export function useModelAssignments() {
	const accessToken = useAccessToken()
	return useQuery({
		...tanstackApi.get('/api/v1/model-assignments').queryOptions,
		enabled: Boolean(accessToken),
		retry: false,
	})
}

export function useModelCatalog(enabled: boolean, staleTime = 0) {
	const accessToken = useAccessToken()
	return useQuery({
		...tanstackApi.get('/api/v1/models').queryOptions,
		enabled: Boolean(accessToken) && enabled,
		staleTime,
		retry: false,
	})
}

export function usePutModelAssignments() {
	const client = useQueryClient()
	return useMutation({
		...tanstackApi.mutation('put', '/api/v1/model-assignments').mutationOptions,
		onSuccess: (saved) =>
			client.setQueryData(
				tanstackApi.get('/api/v1/model-assignments').queryKey,
				saved,
			),
	})
}
