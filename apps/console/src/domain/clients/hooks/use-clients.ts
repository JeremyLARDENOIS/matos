import {
	type QueryClient,
	useMutation,
	useQuery,
	useQueryClient,
} from '@tanstack/react-query'
import { tanstackApi } from '#/api'
import { useIdempotentMutation } from '#/api/idempotency'
import { useAccessToken } from '#/domain/identity/hooks/use-access-token'

interface ClientFilters {
	q?: string
	archived?: boolean
}

function invalidateClientData(client: QueryClient) {
	return client.invalidateQueries({
		predicate: (query) => {
			const [key] = query.queryKey as [{ _id?: string }?]
			return (
				key?._id === '/api/v1/clients' ||
				key?._id === '/api/v1/clients/{client_id}' ||
				key?._id === '/api/v1/projects'
			)
		},
	})
}

export function useClients(filters: ClientFilters = {}) {
	const accessToken = useAccessToken()
	const query: ClientFilters = {}
	if (filters.q) query.q = filters.q
	if (filters.archived) query.archived = true
	return useQuery({
		...tanstackApi.get('/api/v1/clients', { query }).queryOptions,
		enabled: Boolean(accessToken),
	})
}

export function useClient(clientId: string) {
	const accessToken = useAccessToken()
	return useQuery({
		...tanstackApi.get('/api/v1/clients/{client_id}', {
			path: { client_id: clientId },
		}).queryOptions,
		enabled: Boolean(accessToken),
	})
}

export function useCreateClient() {
	const client = useQueryClient()
	return useIdempotentMutation({
		...tanstackApi.mutation('post', '/api/v1/clients').mutationOptions,
		onSuccess: () => invalidateClientData(client),
	})
}

export function useUpdateClient() {
	const client = useQueryClient()
	return useMutation({
		...tanstackApi.mutation('patch', '/api/v1/clients/{client_id}')
			.mutationOptions,
		onSuccess: () => invalidateClientData(client),
	})
}
