import { render, screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'
import type { DraftRange } from '#/domain/metrics/calendar'
import type { Period } from '#/domain/metrics/model'
import { RangePicker } from '#/domain/metrics/ui/range-picker'
import { expectNoAxeViolations } from '#/test-utils/axe'

const TODAY = '2026-12-15'
const EMPTY: DraftRange = { from: '', to: '' }

const setup = (period: Period = '30j', range: DraftRange = EMPTY) => {
	const onChange = vi.fn<(period: Period, range: DraftRange) => void>()
	const view = render(
		<RangePicker
			period={period}
			range={range}
			today={TODAY}
			onChange={onChange}
		/>,
	)
	return { onChange, ...view }
}

const open = async (label = 'Période : 30 derniers jours') => {
	const user = userEvent.setup()
	await user.click(screen.getByRole('button', { name: label }))
	await screen.findByRole('dialog')
	return user
}

const day = (name: RegExp) => screen.getByRole('button', { name })

describe('RangePicker', () => {
	it('labels the trigger with the period and opens the calendar', async () => {
		setup()
		expect(screen.queryByRole('dialog')).toBeNull()
		await open()
		expect(screen.getByText('Choisis la date de début')).toBeTruthy()
		expect(screen.getByText('décembre 2026')).toBeTruthy()
		expect(screen.getByText('novembre 2026')).toBeTruthy()
	})

	it('picks a preset and reports the period with the current range', async () => {
		const { onChange } = setup('30j', { from: '2026-12-01', to: '2026-12-05' })
		const user = await open()
		await user.click(screen.getByRole('button', { name: 'Mois en cours' }))
		expect(onChange).toHaveBeenCalledWith('mois', {
			from: '2026-12-01',
			to: '2026-12-05',
		})
		expect(screen.queryByRole('dialog')).toBeNull()
	})

	it('marks the active preset as pressed', async () => {
		setup('7j')
		await open('Période : 7 derniers jours')
		expect(
			screen
				.getByRole('button', { name: '7 derniers jours' })
				.getAttribute('aria-pressed'),
		).toBe('true')
		expect(
			screen
				.getByRole('button', { name: '30 derniers jours' })
				.getAttribute('aria-pressed'),
		).toBe('false')
	})

	it('picks two days and reports a free range, in either order', async () => {
		const { onChange } = setup()
		const user = await open()
		await user.click(day(/^vendredi 11 décembre 2026$/))
		expect(screen.getByText('Choisis la date de fin')).toBeTruthy()
		expect(onChange).not.toHaveBeenCalled()
		await user.click(day(/^lundi 7 décembre 2026$/))
		expect(onChange).toHaveBeenCalledWith('libre', {
			from: '2026-12-07',
			to: '2026-12-11',
		})
		expect(screen.queryByRole('dialog')).toBeNull()
	})

	it('shows the free range on the trigger', () => {
		setup('libre', { from: '2026-12-01', to: '2026-12-05' })
		expect(
			screen.getByRole('button', { name: /^Période : 1 déc\./ }),
		).toBeTruthy()
	})

	it('disables the days after today', async () => {
		setup()
		await open()
		expect(
			(day(/^mercredi 16 décembre 2026$/) as HTMLButtonElement).disabled,
		).toBe(true)
		expect(
			(day(/^mardi 15 décembre 2026$/) as HTMLButtonElement).disabled,
		).toBe(false)
	})

	it('navigates between months and stops at the current one', async () => {
		setup()
		const user = await open()
		const dialog = screen.getByRole('dialog')
		const next = within(dialog).getByRole('button', { name: 'Mois suivant' })
		expect((next as HTMLButtonElement).disabled).toBe(true)
		await user.click(
			within(dialog).getByRole('button', { name: 'Mois précédent' }),
		)
		expect(within(dialog).getByText('octobre 2026')).toBeTruthy()
		expect(within(dialog).getByText('novembre 2026')).toBeTruthy()
		expect(within(dialog).queryByText('décembre 2026')).toBeNull()
		expect((next as HTMLButtonElement).disabled).toBe(false)
		await user.click(next)
		expect(within(dialog).getByText('décembre 2026')).toBeTruthy()
	})

	it('has no accessibility violation', async () => {
		const { container } = setup()
		await expectNoAxeViolations(container)
		await open()
		await expectNoAxeViolations(document.body)
	})
})
