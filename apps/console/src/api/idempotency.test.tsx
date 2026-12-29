import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { act, renderHook } from '@testing-library/react'
import type { ReactNode } from 'react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { tanstackApi } from '#/api'
import type { Schemas } from '#/api/api.client'
import { IDEMPOTENCY_HEADER, keepsKey } from '#/api/idempotency'
import { uploadAttachment } from '#/domain/tasks/hooks/use-attachment-api'
import {
	useCommentCard,
	useRetryComment,
} from '#/domain/tasks/hooks/use-comment-thread'
import { useCreateCard } from '#/domain/tasks/hooks/use-tasks'
import { ApiRequestError } from '#/lib/api-error'
import { clearAuth } from '#/store/auth.store'
import { mockApi } from '#/test-utils/api-mock'

const UUID =
	/^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/
const CARD = 'c0000000-0000-4000-8000-000000000001'

function reply(status: number, body: unknown) {
	return new Response(JSON.stringify(body), {
		status,
		headers: { 'Content-Type': 'application/json' },
	})
}

function setup() {
	const fetchMock = mockApi({})
	const client = new QueryClient({
		defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
	})
	const wrapper = ({ children }: { children: ReactNode }) => (
		<QueryClientProvider client={client}>{children}</QueryClientProvider>
	)
	const keys = () =>
		fetchMock.mock.calls.map(([, init]) =>
			new Headers(init?.headers).get(IDEMPOTENCY_HEADER),
		)
	return { fetchMock, client, wrapper, keys }
}

const CREATE = { body: { title: 'Relancer Acme' } } as Parameters<
	ReturnType<typeof useCreateCard>['mutateAsync']
>[0]

async function create(result: { current: ReturnType<typeof useCreateCard> }) {
	await act(async () => {
		await result.current.mutateAsync(CREATE).catch(() => undefined)
	})
}

afterEach(() => {
	vi.unstubAllGlobals()
	clearAuth()
})

describe('keepsKey', () => {
	it('keeps the key when the same submission may be retried', () => {
		expect(keepsKey(new TypeError('Failed to fetch'))).toBe(true)
		expect(keepsKey(new ApiRequestError(500, 'internal', 'x'))).toBe(true)
		expect(
			keepsKey(new ApiRequestError(409, 'idempotency_in_progress', 'x')),
		).toBe(true)
	})

	it('drops it when the input is wrong or the request was handled', () => {
		expect(keepsKey(new ApiRequestError(422, 'invalid', 'x'))).toBe(false)
		expect(keepsKey(new ApiRequestError(409, 'conflict', 'x'))).toBe(false)
	})
})

describe('useIdempotentMutation', () => {
	it('sends a UUID Idempotency-Key on a create call', async () => {
		const { fetchMock, wrapper, keys } = setup()
		fetchMock.mockResolvedValueOnce(reply(201, { id: CARD }))
		const { result } = renderHook(() => useCreateCard(), { wrapper })

		await create(result)

		expect(keys()[0]).toMatch(UUID)
	})

	it('sends the same key again after a 500 and after a network error', async () => {
		const { fetchMock, wrapper, keys } = setup()
		fetchMock
			.mockResolvedValueOnce(
				reply(500, { code: 'internal', message: 'x', status: 500 }),
			)
			.mockRejectedValueOnce(new TypeError('Failed to fetch'))
			.mockResolvedValueOnce(reply(201, { id: CARD }))
		const { result } = renderHook(() => useCreateCard(), { wrapper })

		await create(result)
		await create(result)
		await create(result)

		const [first, second, third] = keys()
		expect(first).toMatch(UUID)
		expect(second).toBe(first)
		expect(third).toBe(first)
	})

	it('sends a new key after a success and after a 422', async () => {
		const { fetchMock, wrapper, keys } = setup()
		fetchMock
			.mockResolvedValueOnce(reply(201, { id: CARD }))
			.mockResolvedValueOnce(
				reply(422, { code: 'invalid', message: 'x', status: 422 }),
			)
			.mockResolvedValueOnce(reply(201, { id: CARD }))
		const { result } = renderHook(() => useCreateCard(), { wrapper })

		await create(result)
		await create(result)
		await create(result)

		const [first, second, third] = keys()
		expect(second).not.toBe(first)
		expect(third).not.toBe(second)
	})

	it('sends a fresh key with each attachment upload', async () => {
		const { fetchMock, keys } = setup()
		fetchMock
			.mockResolvedValueOnce(reply(201, { id: 'a1' }))
			.mockResolvedValueOnce(reply(201, { id: 'a2' }))

		await uploadAttachment(new File(['x'], 'a.txt'))
		await uploadAttachment(new File(['x'], 'a.txt'))

		const [first, second] = keys()
		expect(first).toMatch(UUID)
		expect(second).toMatch(UUID)
		expect(second).not.toBe(first)
	})
})

describe('comment retry', () => {
	it('retries a failed comment with the key it was first sent with', async () => {
		const { fetchMock, client, wrapper, keys } = setup()
		client.setQueryData(tanstackApi.get('/api/v1/me').queryOptions.queryKey, {
			subject: 'me',
		} as Schemas.MeResponse)
		client.setQueryData(
			tanstackApi.get('/api/v1/cards/{card_id}', { path: { card_id: CARD } })
				.queryOptions.queryKey,
			{
				card: { id: CARD },
				comments: [],
				runs: [],
			} as unknown as Schemas.CardDetailResponse,
		)
		fetchMock
			.mockRejectedValueOnce(new TypeError('Failed to fetch'))
			.mockResolvedValueOnce(
				reply(201, {
					comment: {
						id: 'k1',
						body: 'Bonjour',
						author_subject: 'me',
						created_at: '2026-12-20T10:00:00Z',
					},
				}),
			)
		const { result } = renderHook(
			() => ({ post: useCommentCard(), retry: useRetryComment() }),
			{ wrapper },
		)

		let tempId = ''
		await act(async () => {
			await result.current.post
				.mutateAsync({ path: { card_id: CARD }, body: { body: 'Bonjour' } })
				.catch(() => undefined)
		})
		const detail = client
			.getQueriesData<{ comments: { id: string; failed?: boolean }[] }>({})
			.flatMap(([, data]) => data?.comments ?? [])
		tempId = detail.find((comment) => comment.failed)?.id ?? ''
		await act(async () => {
			await result.current.retry
				.mutateAsync({ cardId: CARD, tempId })
				.catch(() => undefined)
		})

		const [first, second] = keys()
		expect(tempId).not.toBe('')
		expect(first).toMatch(UUID)
		expect(second).toBe(first)
	})
})
