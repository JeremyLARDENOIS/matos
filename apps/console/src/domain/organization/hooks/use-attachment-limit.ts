import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { tanstackApi } from '#/api'
import { useAccessToken } from '#/domain/identity/hooks/use-access-token'

export function useAttachmentLimit(enabled = true) {
	const accessToken = useAccessToken()
	return useQuery({
		...tanstackApi.get('/api/v1/organization/attachment-limit').queryOptions,
		enabled: enabled && Boolean(accessToken),
	})
}

export function useSetAttachmentLimit() {
	const client = useQueryClient()
	const base = tanstackApi.mutation(
		'put',
		'/api/v1/organization/attachment-limit',
	).mutationOptions
	return useMutation({
		...base,
		onSuccess: () =>
			client.invalidateQueries({
				predicate: (query) => {
					const [key] = query.queryKey as [{ _id?: string }?]
					return key?._id === '/api/v1/organization/attachment-limit'
				},
			}),
	})
}
