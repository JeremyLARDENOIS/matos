import {
	type QueryClient,
	useMutation,
	useQuery,
	useQueryClient,
} from '@tanstack/react-query'
import { tanstackApi } from '#/api'
import type { Schemas } from '#/api/api.client'
import { useIdempotentMutation } from '#/api/idempotency'
import { useAccessToken } from '#/domain/identity/hooks/use-access-token'
import type {
	ProviderGroup,
	ProviderKind,
	RoutingStrategy,
} from '#/domain/providers/model'

export interface ProviderKeysApi {
	groups: ReadonlyArray<ProviderGroup>
	loading: boolean
	error: boolean
	pending: boolean
	refetch: () => void
	addKey: (
		kind: ProviderKind,
		body: Schemas.AddKeyRequest,
	) => Promise<Schemas.KeyResponse>
	updateKey: (keyId: string, body: Schemas.UpdateKeyRequest) => Promise<unknown>
	removeKey: (keyId: string) => Promise<unknown>
	testKey: (keyId: string) => Promise<Schemas.TestKeyResponse>
	setRouting: (
		kind: ProviderKind,
		strategy: RoutingStrategy,
	) => Promise<unknown>
}

function invalidatePrefix(client: QueryClient, prefix: string) {
	return client.invalidateQueries({
		predicate: (query) => {
			const [key] = query.queryKey as [{ _id?: string }?]
			return key?._id === prefix
		},
	})
}

export function useMyProviders() {
	const accessToken = useAccessToken()
	return useQuery({
		...tanstackApi.get('/api/v1/me/providers').queryOptions,
		enabled: Boolean(accessToken),
	})
}

export function useOrgProviders() {
	const accessToken = useAccessToken()
	return useQuery({
		...tanstackApi.get('/api/v1/providers').queryOptions,
		enabled: Boolean(accessToken),
		retry: false,
	})
}

export function useMyProviderKeys(): ProviderKeysApi {
	const client = useQueryClient()
	const query = useMyProviders()
	const refresh = () =>
		Promise.all([
			invalidatePrefix(client, '/api/v1/me/providers'),
			invalidatePrefix(client, '/api/v1/models'),
		])
	const options = { onSuccess: refresh }
	const add = useIdempotentMutation({
		...tanstackApi.mutation('post', '/api/v1/me/providers/{kind}/keys')
			.mutationOptions,
		...options,
	})
	const update = useMutation({
		...tanstackApi.mutation('patch', '/api/v1/me/providers/keys/{key_id}')
			.mutationOptions,
		...options,
	})
	const remove = useMutation({
		...tanstackApi.mutation('delete', '/api/v1/me/providers/keys/{key_id}')
			.mutationOptions,
		...options,
	})
	const test = useMutation(
		tanstackApi.mutation('post', '/api/v1/me/providers/keys/{key_id}/test')
			.mutationOptions,
	)
	const routing = useMutation({
		...tanstackApi.mutation('put', '/api/v1/me/providers/{kind}/routing')
			.mutationOptions,
		...options,
	})
	return {
		groups: query.data?.providers ?? [],
		loading: query.isPending,
		error: query.isError,
		pending:
			add.isPending ||
			update.isPending ||
			remove.isPending ||
			routing.isPending,
		refetch: () => void query.refetch(),
		addKey: (kind, body) => add.mutateAsync({ path: { kind }, body }),
		updateKey: (keyId, body) =>
			update.mutateAsync({ path: { key_id: keyId }, body }),
		removeKey: (keyId) => remove.mutateAsync({ path: { key_id: keyId } }),
		testKey: (keyId) => test.mutateAsync({ path: { key_id: keyId } }),
		setRouting: (kind, strategy) =>
			routing.mutateAsync({ path: { kind }, body: { strategy } }),
	}
}

export function useOrgProviderKeys(): ProviderKeysApi {
	const client = useQueryClient()
	const query = useOrgProviders()
	const refresh = () =>
		Promise.all([
			invalidatePrefix(client, '/api/v1/providers'),
			invalidatePrefix(client, '/api/v1/models'),
		])
	const options = { onSuccess: refresh }
	const add = useIdempotentMutation({
		...tanstackApi.mutation('post', '/api/v1/providers/{kind}/keys')
			.mutationOptions,
		...options,
	})
	const update = useMutation({
		...tanstackApi.mutation('patch', '/api/v1/providers/keys/{key_id}')
			.mutationOptions,
		...options,
	})
	const remove = useMutation({
		...tanstackApi.mutation('delete', '/api/v1/providers/keys/{key_id}')
			.mutationOptions,
		...options,
	})
	const test = useMutation(
		tanstackApi.mutation('post', '/api/v1/providers/keys/{key_id}/test')
			.mutationOptions,
	)
	const routing = useMutation({
		...tanstackApi.mutation('put', '/api/v1/providers/{kind}/routing')
			.mutationOptions,
		...options,
	})
	return {
		groups: query.data?.providers ?? [],
		loading: query.isPending,
		error: query.isError,
		pending:
			add.isPending ||
			update.isPending ||
			remove.isPending ||
			routing.isPending,
		refetch: () => void query.refetch(),
		addKey: (kind, body) => add.mutateAsync({ path: { kind }, body }),
		updateKey: (keyId, body) =>
			update.mutateAsync({ path: { key_id: keyId }, body }),
		removeKey: (keyId) => remove.mutateAsync({ path: { key_id: keyId } }),
		testKey: (keyId) => test.mutateAsync({ path: { key_id: keyId } }),
		setRouting: (kind, strategy) =>
			routing.mutateAsync({ path: { kind }, body: { strategy } }),
	}
}
