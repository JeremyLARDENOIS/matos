import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { act, renderHook, waitFor } from '@testing-library/react'
import type { ReactNode } from 'react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import {
	closeSessionError,
	useCloseSession,
} from '#/domain/tasks/hooks/use-card-sessions'
import { ApiRequestError } from '#/lib/api-error'
import { clearAuth } from '#/store/auth.store'
import { mockApi } from '#/test-utils/api-mock'

const CARD = 'c0000000-0000-4000-8000-000000000001'

afterEach(() => {
	vi.unstubAllGlobals()
	clearAuth()
})

describe('useCloseSession', () => {
	it("closes the session and refreshes only the card's sessions", async () => {
		mockApi({ [`POST /api/v1/cards/${CARD}/sessions/s1/close`]: {} })
		const client = new QueryClient({
			defaultOptions: { mutations: { retry: false } },
		})
		const invalidate = vi.spyOn(client, 'invalidateQueries')
		const wrapper = ({ children }: { children: ReactNode }) => (
			<QueryClientProvider client={client}>{children}</QueryClientProvider>
		)
		const { result } = renderHook(() => useCloseSession(), { wrapper })
		act(() => result.current.mutate({ cardId: CARD, sessionId: 's1' }))
		await waitFor(() => expect(result.current.isSuccess).toBe(true))
		const [filters] = invalidate.mock.calls[0] ?? []
		const predicate = (filters as { predicate: (q: unknown) => boolean })
			.predicate
		const probe = (id: string) => ({ queryKey: [{ _id: id }] })
		expect(predicate(probe('/api/v1/cards/{card_id}/sessions'))).toBe(true)
		expect(predicate(probe('/api/v1/cards/{card_id}'))).toBe(false)
	})
})

describe('closeSessionError', () => {
	it('explains a conflict, and anything else as a failure', () => {
		expect(
			closeSessionError(new ApiRequestError(409, 'conflict', 'x')),
		).toMatch(/un tour est en cours/)
		expect(closeSessionError(new Error('down'))).toMatch(/a échoué/)
	})
})
