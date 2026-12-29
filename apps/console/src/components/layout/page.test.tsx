import { render, screen } from '@testing-library/react'
import { describe, expect, it } from 'vitest'
import { Page } from '#/components/layout/page'

describe('Page', () => {
	it('shrinks its paddings on phones and never scrolls horizontally', () => {
		render(
			<Page>
				<p>contenu</p>
			</Page>,
		)

		const className = screen.getByText('contenu').parentElement?.className ?? ''
		expect(className).toContain('min-w-0')
		expect(className).toContain('px-4')
		expect(className).not.toMatch(/overflow-x-(auto|scroll)/)
	})
})
