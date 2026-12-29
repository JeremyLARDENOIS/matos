import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { tanstackApi } from '#/api'
import { useAccessToken } from '#/domain/identity/hooks/use-access-token'

const PATH = '/api/v1/me/notifications'

export function useNotificationSettings() {
	const accessToken = useAccessToken()
	return useQuery({
		...tanstackApi.get(PATH).queryOptions,
		enabled: Boolean(accessToken),
	})
}

export function useSaveNotificationSettings() {
	const client = useQueryClient()
	const base = tanstackApi.mutation('put', PATH).mutationOptions
	return useMutation({
		...base,
		onSuccess: () =>
			client.invalidateQueries({
				predicate: (query) => {
					const [key] = query.queryKey as [{ _id?: string }?]
					return key?._id === PATH
				},
			}),
	})
}
