import { describe, expect, it } from 'vitest'
import { validateRepository } from '#/domain/transcripts/transcript-rules'

describe('validateRepository', () => {
	it('accepts empty and owner/name', () => {
		expect(validateRepository('')).toBe(undefined)
		expect(validateRepository(' acme/web.app ')).toBe(undefined)
	})

	it('refuses anything else', () => {
		for (const value of ['acme', 'acme/', '/web', 'a/b/c', 'a b/c']) {
			expect(validateRepository(value)).toMatch(/propriétaire\/nom/)
		}
	})
})
