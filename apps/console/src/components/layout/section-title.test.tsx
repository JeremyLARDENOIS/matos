import { render, screen } from '@testing-library/react'
import { describe, expect, it } from 'vitest'
import { SectionTitle } from '#/components/layout/section-title'

describe('SectionTitle', () => {
	it('renders the title as a heading and the grey sentence next to it', () => {
		render(
			<SectionTitle
				title="À traiter"
				description="Ce qui attend une décision humaine."
			/>,
		)

		expect(
			screen.getByRole('heading', { level: 2, name: 'À traiter' }),
		).toBeTruthy()
		expect(screen.getByText('Ce qui attend une décision humaine.')).toBeTruthy()
	})

	it('uses the requested heading level and renders the actions', () => {
		render(
			<SectionTitle
				title="Équipe"
				headingLevel="h3"
				actions={<button type="button">Voir tout</button>}
			/>,
		)

		expect(
			screen.getByRole('heading', { level: 3, name: 'Équipe' }),
		).toBeTruthy()
		expect(screen.getByRole('button', { name: 'Voir tout' })).toBeTruthy()
	})
})
