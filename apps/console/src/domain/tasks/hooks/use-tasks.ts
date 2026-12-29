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
import {
	cardWriteFilters,
	detailStructuralSharing,
	invalidateCards,
} from '#/domain/tasks/hooks/use-comment-thread'
import { useLiveRefetchInterval } from '#/hooks/use-realtime'
import { optimistic } from '#/lib/optimistic'

export {
	discardFailedComment,
	type PendingComment,
	useCommentCard,
	useRetryComment,
} from '#/domain/tasks/hooks/use-comment-thread'

const LIST_ID = '/api/v1/cards'
const CLIENTS_ID = '/api/v1/clients'

function keyId(queryKey: readonly unknown[]): string | undefined {
	const head = queryKey[0]
	return typeof head === 'object' && head !== null
		? (head as { _id?: string })._id
		: undefined
}

function mapCard(
	data: unknown,
	queryKey: readonly unknown[],
	cardId: string,
	change: (card: Schemas.CardResponse) => Schemas.CardResponse,
): unknown {
	if (keyId(queryKey) === LIST_ID) {
		const list = data as Schemas.CardListResponse
		return Array.isArray(list.items)
			? {
					...list,
					items: list.items.map((card) =>
						card.id === cardId ? change(card) : card,
					),
				}
			: data
	}
	const detail = data as Schemas.CardDetailResponse
	return detail.card ? { ...detail, card: change(detail.card) } : data
}

export function applyCardPatch(
	card: Schemas.CardResponse,
	body: Schemas.PatchCardRequest,
	clientRef: (id: string) => Schemas.ClientRefResponse | null = () => null,
): Schemas.CardResponse {
	const next = { ...card }
	if (body.title != null) next.title = body.title
	if (body.description != null) next.description = body.description
	if (body.priority != null) next.priority = body.priority
	if (body.labels != null) next.labels = body.labels
	if (body.repositories != null) next.repositories = body.repositories
	if (body.acceptance_criteria != null) {
		next.acceptance_criteria = body.acceptance_criteria
	}
	if (body.assignee_agent_id !== undefined) {
		if (body.assignee_agent_id !== card.assignee_agent_id) next.model = null
		next.assignee_agent_id = body.assignee_agent_id
	}
	if (body.model !== undefined) next.model = body.model
	if (body.assignee_subject !== undefined) {
		next.assignee_subject = body.assignee_subject
	}
	if (body.due_date !== undefined) next.due_date = body.due_date
	if (body.estimate !== undefined) next.estimate = body.estimate
	if (body.parent_id !== undefined) next.parent_id = body.parent_id
	if (body.project_id === null) next.project = null
	if (body.client_id === null) next.client = null
	else if (body.client_id !== undefined) {
		next.client = clientRef(body.client_id) ?? next.client
	}
	return next
}

export function useCards() {
	const accessToken = useAccessToken()
	return useQuery({
		...tanstackApi.get('/api/v1/cards', { query: {} }).queryOptions,
		enabled: Boolean(accessToken),
	})
}

export function useLiveCards() {
	const accessToken = useAccessToken()
	const refetchInterval = useLiveRefetchInterval()
	return useQuery({
		...tanstackApi.get('/api/v1/cards', { query: {} }).queryOptions,
		enabled: Boolean(accessToken),
		refetchInterval,
	})
}

export function useCard(cardId: string) {
	const accessToken = useAccessToken()
	return useQuery({
		...tanstackApi.get('/api/v1/cards/{card_id}', {
			path: { card_id: cardId },
		}).queryOptions,
		structuralSharing: detailStructuralSharing,
		enabled: Boolean(accessToken),
	})
}

export function useCreateCard() {
	const client = useQueryClient()
	return useIdempotentMutation({
		...tanstackApi.mutation('post', '/api/v1/cards').mutationOptions,
		onSuccess: () => invalidateCards(client),
	})
}

export function useDeleteCard() {
	const client = useQueryClient()
	return useMutation({
		...tanstackApi.mutation('delete', '/api/v1/cards/{card_id}')
			.mutationOptions,
		onSuccess: () =>
			client.invalidateQueries({
				predicate: (query) => keyId(query.queryKey) === LIST_ID,
			}),
	})
}

function cachedClient(
	client: QueryClient,
	id: string,
): Schemas.ClientRefResponse | null {
	for (const [, data] of client.getQueriesData<Schemas.ClientListResponse>({
		predicate: (query) => keyId(query.queryKey) === CLIENTS_ID,
	})) {
		const found = data?.items?.find((item) => item.client.id === id)
		if (found) return { id, name: found.client.name }
	}
	return null
}

const CARD_UPDATE_SCOPE = 'card-update'

export function useUpdateCard() {
	const client = useQueryClient()
	const base = tanstackApi.mutation(
		'patch',
		'/api/v1/cards/{card_id}',
	).mutationOptions
	const updates = optimistic<Parameters<typeof base.mutationFn>[0]>(client, {
		filters: (vars) => cardWriteFilters(vars.path.card_id),
		update: (data, vars, key) =>
			mapCard(data, key, vars.path.card_id, (card) =>
				applyCardPatch(card, vars.body, (id) => cachedClient(client, id)),
			),
		invalidate: invalidateCards,
	})
	return useMutation({
		...base,
		...updates,
		scope: { id: CARD_UPDATE_SCOPE },
		mutationFn: (vars) =>
			base.mutationFn({
				...vars,
				body: {
					...vars.body,
					expected_version:
						cachedVersion(client, vars.path.card_id) ??
						vars.body.expected_version,
				},
			}),
		onSuccess: (card, vars) =>
			setCachedVersion(client, vars.path.card_id, card.version),
	})
}

function cachedVersion(
	client: QueryClient,
	cardId: string,
): number | undefined {
	let version: number | undefined
	for (const [key, data] of client.getQueriesData(cardWriteFilters(cardId))) {
		mapCard(data, key, cardId, (card) => {
			version = Math.max(version ?? card.version, card.version)
			return card
		})
	}
	return version
}

function setCachedVersion(
	client: QueryClient,
	cardId: string,
	version: number,
) {
	for (const [key] of client.getQueriesData(cardWriteFilters(cardId))) {
		client.setQueryData(key, (data: unknown) =>
			data === undefined
				? data
				: mapCard(data, key, cardId, (card) => ({ ...card, version })),
		)
	}
}

export function useMoveCard() {
	const client = useQueryClient()
	const base = tanstackApi.mutation(
		'post',
		'/api/v1/cards/{card_id}/move',
	).mutationOptions
	return useMutation({
		...base,
		...optimistic<Parameters<typeof base.mutationFn>[0]>(client, {
			filters: (vars) => cardWriteFilters(vars.path.card_id),
			update: (data, vars, key) =>
				mapCard(data, key, vars.path.card_id, (card) => ({
					...card,
					column: vars.body.to,
				})),
			invalidate: invalidateCards,
		}),
	})
}
