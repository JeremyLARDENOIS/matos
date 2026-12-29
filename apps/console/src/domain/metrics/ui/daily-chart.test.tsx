import { render, screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it } from 'vitest'
import type { DayPoint } from '#/domain/metrics/charts'
import { DailyChart } from '#/domain/metrics/ui/daily-chart'
import { expectNoAxeViolations } from '#/test-utils/axe'

const POINTS: DayPoint[] = [
	{
		day: '2026-12-01',
		cost_micros: 2_000_000,
		input_tokens: 1_000,
		output_tokens: 500,
	},
	{
		day: '2026-12-02',
		cost_micros: 0,
		input_tokens: 0,
		output_tokens: 0,
	},
	{
		day: '2026-12-03',
		cost_micros: 3_000_000,
		input_tokens: 2_000_000,
		output_tokens: 100,
	},
]

const bars = () => screen.getAllByRole('button', { name: /\s:\s/ })

describe('DailyChart', () => {
	it('renders one bar per point inside the labelled chart', () => {
		render(<DailyChart points={POINTS} />)
		expect(
			screen.getByRole('group', { name: 'Évolution du coût, 3 jours' }),
		).toBeTruthy()
		expect(bars()).toHaveLength(3)
		expect(bars()[0]?.getAttribute('aria-label')).toMatch(
			/^mardi\s1\sdécembre\s:\s.*2,00/,
		)
	})

	it('shows the detail of a day on focus', async () => {
		const user = userEvent.setup()
		render(<DailyChart points={POINTS} />)
		await user.hover(bars()[2] as HTMLElement)
		expect(screen.getByRole('status').textContent).toMatch(/2 M entrée/)
	})

	it('switches between per-day and cumulative', async () => {
		const user = userEvent.setup()
		render(<DailyChart points={POINTS} />)
		const perDay = screen.getByRole('button', { name: 'Par jour' })
		const cumulative = screen.getByRole('button', { name: 'Cumulé' })
		expect(perDay.getAttribute('aria-pressed')).toBe('true')
		expect(bars()[2]?.getAttribute('aria-label')).toMatch(/3,00/)
		await user.click(cumulative)
		expect(cumulative.getAttribute('aria-pressed')).toBe('true')
		expect(perDay.getAttribute('aria-pressed')).toBe('false')
		expect(bars()[2]?.getAttribute('aria-label')).toMatch(/5,00/)
	})

	it('toggles the table with the values of each day', async () => {
		const user = userEvent.setup()
		render(<DailyChart points={POINTS} />)
		await user.click(screen.getByRole('button', { name: 'Voir le tableau' }))
		const table = screen.getByRole('table')
		expect(within(table).getAllByRole('row')).toHaveLength(4)
		expect(within(table).getByText('2026-12-03')).toBeTruthy()
		expect(within(table).getByText('2 M')).toBeTruthy()
		expect(screen.queryByRole('group')).toBeNull()
		await user.click(screen.getByRole('button', { name: 'Voir le graphique' }))
		expect(screen.queryByRole('table')).toBeNull()
	})

	it('draws the previous period legend only when given', () => {
		const { rerender } = render(<DailyChart points={POINTS} />)
		expect(screen.queryByText('Période précédente')).toBeNull()
		rerender(<DailyChart points={POINTS} previous={POINTS} />)
		expect(screen.getByText('Période précédente')).toBeTruthy()
	})

	it('has no accessibility violation', async () => {
		const user = userEvent.setup()
		const { container } = render(
			<DailyChart points={POINTS} previous={POINTS} />,
		)
		await expectNoAxeViolations(container)
		await user.click(screen.getByRole('button', { name: 'Voir le tableau' }))
		await expectNoAxeViolations(container)
	})

	it('renders without points', () => {
		expect(() => render(<DailyChart points={[]} />)).not.toThrow()
	})
})
