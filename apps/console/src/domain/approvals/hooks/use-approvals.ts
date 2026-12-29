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

export function invalidateApprovals(client: QueryClient) {
	return client.invalidateQueries({
		predicate: (query) => {
			const [key] = query.queryKey as [{ _id?: string }?]
			return key?._id?.startsWith('/api/v1/approvals') ?? false
		},
	})
}

/** Sans statut, les 200 dernières demandes de l'organisation, tous statuts confondus. */
export function useApprovals(status?: Schemas.ApprovalStatusDto) {
	const accessToken = useAccessToken()
	return useQuery({
		...tanstackApi.get('/api/v1/approvals', {
			query: status ? { status } : {},
		}).queryOptions,
		enabled: Boolean(accessToken),
	})
}

/** Nombre d'approbations en attente pour toute l'organisation. */
export function usePendingApprovalsCount(): number {
	return useApprovals('pending').data?.pending ?? 0
}

export function useDecideApproval() {
	const client = useQueryClient()
	return useMutation({
		...tanstackApi.mutation('post', '/api/v1/approvals/{approval_id}/decide')
			.mutationOptions,
		onSettled: () => invalidateApprovals(client),
	})
}

export function invalidateEnvelopes(client: QueryClient) {
	return client.invalidateQueries({
		predicate: (query) => {
			const [key] = query.queryKey as [{ _id?: string }?]
			return key?._id?.startsWith('/api/v1/approval-envelopes') ?? false
		},
	})
}

export function useEnvelopes(includeInactive: boolean) {
	const accessToken = useAccessToken()
	return useQuery({
		...tanstackApi.get('/api/v1/approval-envelopes', {
			query: { include_inactive: includeInactive },
		}).queryOptions,
		enabled: Boolean(accessToken),
	})
}

export function useCreateEnvelope() {
	const client = useQueryClient()
	return useIdempotentMutation({
		...tanstackApi.mutation('post', '/api/v1/approval-envelopes')
			.mutationOptions,
		onSettled: () => invalidateEnvelopes(client),
	})
}

export function useRevokeEnvelope() {
	const client = useQueryClient()
	return useMutation({
		...tanstackApi.mutation(
			'delete',
			'/api/v1/approval-envelopes/{envelope_id}',
		).mutationOptions,
		onSettled: () => invalidateEnvelopes(client),
	})
}
