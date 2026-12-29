import { render, screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'
import type { Schemas } from '#/api/api.client'
import { BudgetsList } from '#/domain/audit/ui/budgets-list'
import { expectNoAxeViolations } from '#/test-utils/axe'
import { pickOption } from '#/test-utils/select'

const IRIS = 'a0000000-0000-4000-8000-000000000001'
const NOVA = 'a0000000-0000-4000-8000-000000000002'

const budget = (
	extra: Partial<Schemas.BudgetResponse> = {},
): Schemas.BudgetResponse => ({
	id: 'b-org',
	override_cents: 0,
	scope: 'organization',
	monthly_limit_cents: 40_000,
	alert_threshold_percent: 80,
	spent_micros: 100_000_000,
	percent: 25,
	alert: false,
	exceeded: false,
	updated_by: 'admin',
	updated_at: '2026-12-01T00:00:00Z',
	...extra,
})

const BUDGETS: Schemas.BudgetsResponse = {
	month_start: '2026-12-01',
	month_end: '2027-01-01',
	spent_micros: 100_000_000,
	reserved_micros: 50_000_000,
	overrides: [
		{
			id: 'o1',
			budget_id: 'b-iris',
			extra_cents: 2_500,
			reason: 'Pic de retours',
			granted_by: 'Camille',
			created_at: '2026-12-02T00:00:00Z',
			expires_at: '2026-12-31T00:00:00Z',
		},
	],
	items: [
		budget(),
		budget({
			id: 'b-iris',
			scope: 'agent',
			agent_id: IRIS,
			agent_name: 'Iris',
			monthly_limit_cents: 10_000,
			percent: 120,
			exceeded: true,
		}),
	],
}

const AGENTS = [
	{ id: IRIS, name: 'Iris' },
	{ id: NOVA, name: 'Nova' },
]

const MEMBERS = [
	{ subject: 'user-alice', name: 'Alice Martin' },
	{ subject: 'user-bob', name: 'Bob Durand' },
]

const setup = (extra: Partial<Parameters<typeof BudgetsList>[0]> = {}) => {
	const onSave = vi.fn()
	const onGrant = vi.fn()
	const view = render(
		<BudgetsList
			budgets={BUDGETS}
			agents={AGENTS}
			members={MEMBERS}
			saving={false}
			error={null}
			onSave={onSave}
			admin
			granting={false}
			grantError={null}
			onGrant={onGrant}
			{...extra}
		/>,
	)
	return { onSave, onGrant, ...view }
}

describe('BudgetsList', () => {
	it('shows the budgets, their state and the overrides', () => {
		setup()
		expect(screen.getByText('Organisation')).toBeTruthy()
		expect(screen.getByText('Iris')).toBeTruthy()
		expect(screen.getByText('Dépassé')).toBeTruthy()
		expect(screen.getByText(/Dérogation de \+.*Pic de retours/)).toBeTruthy()
		expect(
			screen.getByRole('progressbar', { name: 'Budget consommé : Iris' }),
		).toBeTruthy()
	})

	it('edits a limit and saves the request', async () => {
		const user = userEvent.setup()
		const { onSave } = setup()
		await user.click(
			screen.getByRole('button', { name: 'Modifier les budgets' }),
		)
		const limit = screen.getByRole('textbox', {
			name: 'Limite mensuelle (USD) : Organisation',
		})
		await user.clear(limit)
		await user.type(limit, '500')
		await user.click(screen.getByRole('button', { name: 'Enregistrer' }))
		expect(onSave).toHaveBeenCalledTimes(1)
		expect(onSave.mock.calls[0]?.[0]).toEqual({
			organization: {
				monthly_limit_cents: 50_000,
				alert_threshold_percent: 80,
			},
			agents: [
				{
					agent_id: IRIS,
					monthly_limit_cents: 10_000,
					alert_threshold_percent: 80,
				},
			],
			members: [],
		})
	})

	it('adds and removes a row', async () => {
		const user = userEvent.setup()
		setup()
		await user.click(
			screen.getByRole('button', { name: 'Modifier les budgets' }),
		)
		await pickOption(
			screen.getByRole('combobox', { name: 'Ajouter un budget' }),
			'Nova',
		)
		expect(
			screen.getByRole('textbox', {
				name: 'Limite mensuelle (USD) : Nova',
			}),
		).toBeTruthy()
		await user.click(
			screen.getByRole('button', { name: 'Retirer le budget : Nova' }),
		)
		expect(
			screen.queryByRole('textbox', {
				name: 'Limite mensuelle (USD) : Nova',
			}),
		).toBeNull()
	})

	it('shows a member budget with the member name', () => {
		setup({
			budgets: {
				...BUDGETS,
				items: [
					...BUDGETS.items,
					budget({
						id: 'b-alice',
						scope: 'member',
						member_subject: 'user-alice',
						member_name: 'Alice Martin',
						monthly_limit_cents: 5_000,
					}),
				],
			},
		})
		expect(screen.getByText('Alice Martin (membre)')).toBeTruthy()
		expect(
			screen.getByRole('progressbar', {
				name: 'Budget consommé : Alice Martin (membre)',
			}),
		).toBeTruthy()
	})

	it('lets an admin add a member budget and saves it', async () => {
		const user = userEvent.setup()
		const { onSave } = setup()
		await user.click(
			screen.getByRole('button', { name: 'Modifier les budgets' }),
		)
		await pickOption(
			screen.getByRole('combobox', { name: 'Ajouter un budget' }),
			'Bob Durand (membre)',
		)
		const limit = screen.getByRole('textbox', {
			name: 'Limite mensuelle (USD) : Bob Durand (membre)',
		})
		await user.type(limit, '75')
		await user.click(screen.getByRole('button', { name: 'Enregistrer' }))
		expect(onSave).toHaveBeenCalledTimes(1)
		expect(onSave.mock.calls[0]?.[0]).toMatchObject({
			members: [
				{
					member_subject: 'user-bob',
					monthly_limit_cents: 7_500,
					alert_threshold_percent: 80,
				},
			],
		})
	})

	it('offers only the members without a budget yet', async () => {
		const user = userEvent.setup()
		setup({
			budgets: {
				...BUDGETS,
				items: [
					budget({
						id: 'b-alice',
						scope: 'member',
						member_subject: 'user-alice',
						member_name: 'Alice Martin',
					}),
				],
			},
		})
		await user.click(
			screen.getByRole('button', { name: 'Modifier les budgets' }),
		)
		await user.click(
			screen.getByRole('combobox', { name: 'Ajouter un budget' }),
		)
		const list = await screen.findByRole('listbox')
		expect(
			within(list).queryByRole('option', { name: 'Alice Martin (membre)' }),
		).toBeNull()
		expect(
			within(list).getByRole('option', { name: 'Bob Durand (membre)' }),
		).toBeTruthy()
	})

	it('rejects an invalid limit without saving', async () => {
		const user = userEvent.setup()
		const { onSave } = setup()
		await user.click(
			screen.getByRole('button', { name: 'Modifier les budgets' }),
		)
		const limit = screen.getByRole('textbox', {
			name: 'Limite mensuelle (USD) : Iris',
		})
		await user.clear(limit)
		await user.click(screen.getByRole('button', { name: 'Enregistrer' }))
		expect(onSave).not.toHaveBeenCalled()
		expect(screen.getByText('Montant invalide pour Iris.')).toBeTruthy()
	})

	it('grants an override from the dialog', async () => {
		const user = userEvent.setup()
		const { onGrant } = setup()
		await user.click(
			screen.getByRole('button', { name: 'Accorder une dérogation : Iris' }),
		)
		const dialog = await screen.findByRole('dialog')
		await user.type(
			within(dialog).getByLabelText(/Montant supplémentaire/),
			'25',
		)
		await user.type(within(dialog).getByLabelText(/Motif/), 'Pic de retours')
		await user.click(within(dialog).getByRole('button', { name: 'Accorder' }))
		expect(onGrant).toHaveBeenCalledTimes(1)
		expect(onGrant.mock.calls[0]?.[0]).toBe('b-iris')
		expect(onGrant.mock.calls[0]?.[1]).toEqual({
			extra_cents: 2_500,
			reason: 'Pic de retours',
		})
	})

	it('hides the override action from a non-admin', () => {
		setup({ admin: false })
		expect(
			screen.queryByRole('button', { name: /Accorder une dérogation/ }),
		).toBeNull()
	})

	it('has no accessibility violation', async () => {
		const user = userEvent.setup()
		const { container } = setup()
		await expectNoAxeViolations(container)
		await user.click(
			screen.getByRole('button', { name: 'Modifier les budgets' }),
		)
		await expectNoAxeViolations(container)
	})
})
