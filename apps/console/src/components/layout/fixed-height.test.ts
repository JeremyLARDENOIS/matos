import { describe, expect, it } from 'vitest'
import { fillsScreen } from '#/components/layout/fixed-height'

describe('fillsScreen', () => {
	it('keeps the board and the task pages within the screen', () => {
		expect(fillsScreen('/tasks', { vue: 'tableau' })).toBe(true)
		expect(fillsScreen('/tasks/', { vue: 'tableau' })).toBe(true)
		expect(fillsScreen('/tasks/01a2b3bb', {})).toBe(true)
	})

	it('lets the list and the other pages grow', () => {
		expect(fillsScreen('/tasks', { vue: 'liste' })).toBe(false)
		expect(fillsScreen('/tasks', {})).toBe(false)
		expect(fillsScreen('/agents', { vue: 'tableau' })).toBe(false)
	})
})
