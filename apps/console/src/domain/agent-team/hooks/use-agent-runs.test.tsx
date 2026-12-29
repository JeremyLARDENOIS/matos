import { renderHook, waitFor } from '@testing-library/react'
import type { ReactNode } from 'react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import type { Schemas } from '#/api/api.client'
import { useAgentRuns } from '#/domain/agent-team/hooks/use-agent-runs'
import { clearAuth } from '#/store/auth.store'
import { mockApi, withQueryClient } from '#/test-utils/api-mock'

const SINCE = '2026-12-01T00:00:00Z'

const page = (createdAt: string): ReadonlyArray<Schemas.RunResponse> =>
	Array.from({ length: 100 }, (_, index) => ({
		id: `r-${index}`,
		created_at: createdAt,
		initiated_by: 'u',
		pipeline: [],
		status: 'succeeded',
	}))

function load(items: ReadonlyArray<Schemas.RunResponse>) {
	const fetchMock = mockApi({
		'GET /api/v1/runs': { items, total: 5000 },
	})
	const { result } = renderHook(() => useAgentRuns('a-dev', SINCE), {
		wrapper: ({ children }: { children: ReactNode }) =>
			withQueryClient(children),
	})
	return { fetchMock, result }
}

describe('useAgentRuns', () => {
	afterEach(() => {
		vi.unstubAllGlobals()
		clearAuth()
	})

	it('stops at the first page that reaches the start of the period', async () => {
		const { fetchMock, result } = load(page('2026-11-30T00:00:00Z'))
		await waitFor(() => expect(result.current.isSuccess).toBe(true))
		expect(fetchMock).toHaveBeenCalledTimes(1)
		expect(result.current.data?.complete).toBe(true)
	})

	it('says the runs are incomplete past ten pages', async () => {
		const { fetchMock, result } = load(page('2026-12-20T00:00:00Z'))
		await waitFor(() => expect(result.current.isSuccess).toBe(true))
		expect(fetchMock).toHaveBeenCalledTimes(10)
		expect(String(fetchMock.mock.calls.at(-1)?.[0])).toContain('offset=900')
		expect(result.current.data?.complete).toBe(false)
		expect(result.current.data?.runs).toHaveLength(1000)
	})
})
