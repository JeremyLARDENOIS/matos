import { render } from '@testing-library/react'
import { describe, expect, it } from 'vitest'
import type { ProviderTypeId } from '#/domain/providers/model'
import { ProviderLogo } from '#/domain/providers/ui/provider-logo'

describe('ProviderLogo', () => {
	it.each<[ProviderTypeId, string]>([
		['claude_code', 'text-provider-claude'],
		['anthropic', 'text-foreground'],
		['mistral', 'text-provider-mistral'],
		['openai', 'text-foreground'],
		['google', 'text-provider-google'],
		['openai_compatible', 'text-muted-foreground'],
	])('shows %s in its brand colour', (type, colour) => {
		const { container } = render(<ProviderLogo type={type} />)
		const logo = container.querySelector(`[data-logo="${type}"]`)
		expect(logo?.classList.contains(colour)).toBe(true)
	})
})
