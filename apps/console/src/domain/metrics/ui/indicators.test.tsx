import { render, screen } from '@testing-library/react'
import { describe, expect, it } from 'vitest'
import { Indicators } from '#/domain/metrics/ui/indicators'

describe('Indicators', () => {
	it('pairs each label with its value and detail', () => {
		render(
			<Indicators
				items={[
					{
						label: 'Coût',
						value: '12,40 $',
						sub: '+4 % vs période précédente',
					},
					{ label: 'Jetons', value: '2,4 M' },
				]}
			/>,
		)
		const terms = screen.getAllByRole('term').map((term) => term.textContent)
		expect(terms).toEqual(['Coût', 'Jetons'])
		const values = screen
			.getAllByRole('definition')
			.map((value) => value.textContent)
		expect(values).toEqual(['12,40 $', '+4 % vs période précédente', '2,4 M'])
	})
})
