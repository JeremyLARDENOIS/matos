import { render, screen } from '@testing-library/react'
import { describe, expect, it } from 'vitest'
import { topSlices } from '#/domain/metrics/charts'
import { CostBar } from '#/domain/metrics/ui/cost-bar'

const total = {
	input_tokens: 2_000_000,
	output_tokens: 400_000,
	cost_micros: 4_000_000,
}

describe('CostBar', () => {
	it('reads the share of each row in its label and legend', () => {
		const slices = topSlices([
			{ key: 'a', label: 'Exécutant', value: 3_000_000 },
			{ key: 'b', label: 'Rédacteur', value: 1_000_000 },
		])
		render(
			<CostBar
				subject="agent"
				slices={slices}
				total={total}
				runs={1272}
				slotOf={() => 0}
			/>,
		)
		expect(screen.getByRole('heading', { name: 'Coût par agent' })).toBeTruthy()
		expect(
			screen.getByRole('img', {
				name: /^Coût réparti par agent : Exécutant 75\s%, Rédacteur 25\s%$/,
			}),
		).toBeTruthy()
		expect(screen.getByText(/2,4 M jetons · 1\s272 exécutions/)).toBeTruthy()
		expect(screen.getAllByRole('listitem')).toHaveLength(2)
	})

	it('says so when nothing was spent', () => {
		render(
			<CostBar
				subject="projet"
				slices={[]}
				total={{ input_tokens: 0, output_tokens: 0, cost_micros: 0 }}
				slotOf={() => 0}
			/>,
		)
		expect(screen.getByText('Aucun coût sur cette période.')).toBeTruthy()
		expect(screen.queryByRole('img')).toBeNull()
		expect(screen.queryByText(/exécution/)).toBeNull()
	})
})
