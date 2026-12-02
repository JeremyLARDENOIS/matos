import { describe, expect, it } from 'vitest'
import { authModeOf } from '#/lib/runtime-config'

describe('authModeOf', () => {
	it('turns sign-in off only for an explicit none', () => {
		expect(authModeOf('none')).toBe('none')
	})

	it('keeps sign-in for anything else, a typo or an unset placeholder included', () => {
		expect(authModeOf('oidc')).toBe('oidc')
		expect(authModeOf(undefined)).toBe('oidc')
		expect(authModeOf('')).toBe('oidc')
		// biome-ignore lint/suspicious/noTemplateCurlyInString: the placeholder config.json keeps when AUTH_MODE is unset
		expect(authModeOf('${AUTH_MODE}')).toBe('oidc')
		expect(authModeOf('nope')).toBe('oidc')
	})
})
