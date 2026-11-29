import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { tanstackApi } from '#/api'
import { useAccessToken } from '#/domain/identity/hooks/use-access-token'

/** L'agent avec lequel démarre une nouvelle tâche, ou `null` s'il n'y en a pas. */
export function useDefaultAgent() {
	const accessToken = useAccessToken()
	return useQuery({
		...tanstackApi.get('/api/v1/organization/default-agent').queryOptions,
		enabled: Boolean(accessToken),
	})
}

export function useSetDefaultAgent() {
	const client = useQueryClient()
	return useMutation({
		...tanstackApi.mutation('put', '/api/v1/organization/default-agent')
			.mutationOptions,
		onSuccess: () =>
			client.invalidateQueries({
				predicate: (query) => {
					const [key] = query.queryKey as [{ _id?: string }?]
					return (
						key?._id?.startsWith('/api/v1/organization/default-agent') ?? false
					)
				},
			}),
	})
}
