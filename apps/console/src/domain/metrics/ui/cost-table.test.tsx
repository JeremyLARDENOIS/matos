import { render, screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it } from 'vitest'
import type { CostRow } from '#/domain/metrics/rows'
import { CostTable, initialsOf } from '#/domain/metrics/ui/cost-table'

const figures = {
	input_tokens: 1_000,
	output_tokens: 500,
	cost_micros: 2_000_000,
}

const ROWS: CostRow[] = [
	{
		key: 'ann',
		label: 'ann@example.test',
		figures,
		details: [{ key: 'claude', label: 'claude-code', figures, details: [] }],
	},
	{ key: 'bob', label: 'Bob Martin', figures, details: [] },
]

describe('CostTable', () => {
	it('renders the chosen columns and a total row', () => {
		render(
			<CostTable
				subject="Personne"
				kind="person"
				columns={['input', 'output', 'cost']}
				rows={ROWS}
				total={{
					input_tokens: 2_000,
					output_tokens: 1_000,
					cost_micros: 4_000_000,
				}}
			/>,
		)
		expect(
			screen.getAllByRole('columnheader').map((head) => head.textContent),
		).toEqual(['Personne', 'Entrée', 'Sortie', 'Coût'])
		const total = screen.getByRole('rowheader', { name: 'Total' }).closest('tr')
		if (!total) throw new Error('total row not found')
		const cells = within(total)
			.getAllByRole('cell')
			.map((cell) => cell.textContent)
		expect(cells.slice(0, 2)).toEqual(['2 k', '1 k'])
		expect(cells[2]).toMatch(/^4,00/)
	})

	it('unfolds a row on its details from the keyboard', async () => {
		render(
			<CostTable
				subject="Personne"
				kind="person"
				columns={['cost']}
				rows={ROWS}
				total={figures}
			/>,
		)
		const toggle = screen.getByRole('button', { name: /ann@example.test/ })
		expect(toggle.getAttribute('aria-expanded')).toBe('false')
		expect(screen.queryByRole('cell', { name: 'claude-code' })).toBeNull()
		toggle.focus()
		await userEvent.keyboard('{Enter}')
		expect(toggle.getAttribute('aria-expanded')).toBe('true')
		expect(screen.getByRole('cell', { name: 'claude-code' })).toBeTruthy()
		expect(screen.queryByRole('button', { name: /Bob Martin/ })).toBeNull()
	})

	it('draws a crab for an agent row', () => {
		render(
			<CostTable
				subject="Agent"
				kind="agent"
				columns={['runs', 'cost']}
				rows={[
					{
						key: 'iris',
						label: 'Iris',
						sub: 'qwen3-32b',
						hue: 120,
						runs: 3,
						figures,
						details: [],
					},
				]}
				total={figures}
				runs={3}
			/>,
		)
		const row = screen.getByRole('rowheader', { name: /Iris/ })
		expect(row.querySelector('svg')).toBeTruthy()
		expect(row.textContent).toContain('qwen3-32b')
	})
})

describe('initialsOf', () => {
	it('takes two letters from a name or an e-mail', () => {
		expect(initialsOf('Bob Martin')).toBe('BM')
		expect(initialsOf('camille.leroy@example.test')).toBe('CL')
		expect(initialsOf('ann@example.test')).toBe('AN')
	})
})
