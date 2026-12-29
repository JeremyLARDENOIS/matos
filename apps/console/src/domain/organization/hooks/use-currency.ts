import {
	QueryClient,
	QueryClientContext,
	useMutation,
	useQuery,
	useQueryClient,
} from '@tanstack/react-query'
import { useContext } from 'react'
import { tanstackApi } from '#/api'
import { useAccessToken } from '#/domain/identity/hooks/use-access-token'

const DETACHED = new QueryClient()

export function useCurrency(enabled = true) {
	const accessToken = useAccessToken()
	const client = useContext(QueryClientContext)
	return useQuery(
		{
			...tanstackApi.get('/api/v1/organization/currency').queryOptions,
			enabled: enabled && Boolean(accessToken) && client !== undefined,
			staleTime: 5 * 60_000,
		},
		client ?? DETACHED,
	)
}

export function useSetCurrency() {
	const client = useQueryClient()
	const base = tanstackApi.mutation(
		'put',
		'/api/v1/organization/currency',
	).mutationOptions
	return useMutation({
		...base,
		onSuccess: () =>
			client.invalidateQueries({
				predicate: (query) => {
					const [key] = query.queryKey as [{ _id?: string }?]
					return key?._id === '/api/v1/organization/currency'
				},
			}),
	})
}
