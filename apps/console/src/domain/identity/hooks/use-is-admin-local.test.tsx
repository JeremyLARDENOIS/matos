import { renderHook } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'
import { useIsAdmin } from '#/domain/identity/hooks/use-is-admin'

vi.mock('#/lib/runtime-config', async (original) => ({
	...(await original<typeof import('#/lib/runtime-config')>()),
	isSignInDisabled: () => true,
}))

describe('useIsAdmin without sign-in', () => {
	it('is true: the single local user is an administrator, as for the API', () => {
		const { result } = renderHook(() => useIsAdmin())
		expect(result.current).toBe(true)
	})
})
