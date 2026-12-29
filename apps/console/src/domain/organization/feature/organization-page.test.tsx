import { fireEvent, screen, waitFor, within } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { renderAtPath } from '#/components/layout/test-router'
import { OrganizationPage } from '#/domain/organization/feature/organization-page'
import { jsonBody } from '#/domain/tasks/test-fixtures'
import { clearAuth, setAuth } from '#/store/auth.store'
import {
	type MockRoutes,
	mockApi,
	withQueryClient,
} from '#/test-utils/api-mock'
import { pickOption } from '#/test-utils/select'

const MIB = 1024 * 1024
const LIMIT = 'GET /api/v1/organization/attachment-limit'
const SET = 'PUT /api/v1/organization/attachment-limit'
const CURRENCY = 'GET /api/v1/organization/currency'
const SET_CURRENCY = 'PUT /api/v1/organization/currency'

function base64Url(value: string): string {
	return btoa(value).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '')
}

function token(roles: string[]): string {
	return `${base64Url('{"alg":"none"}')}.${base64Url(JSON.stringify({ realm_access: { roles } }))}.sig`
}

afterEach(() => {
	vi.unstubAllGlobals()
	clearAuth()
})

const BASE: MockRoutes = {
	'GET /api/v1/me': {
		subject: 'u1',
		organization: { id: 'o1', name: 'Matos Demo', slug: 'matos-demo' },
	},
	'GET /api/v1/members': {
		items: [
			{ subject: 'u1', name: 'Nathael', last_seen_at: '2026-12-19T10:00:00Z' },
			{ subject: 'u2', name: 'Camille', last_seen_at: '2026-12-19T10:00:00Z' },
		],
	},
	'GET /api/v1/budgets': {
		month_start: '2026-12-01',
		month_end: '2027-01-01',
		spent_micros: 0,
		reserved_micros: 0,
		overrides: [],
		items: [
			{
				id: 'b-org',
				scope: 'organization',
				monthly_limit_cents: 5_000,
				alert_threshold_percent: 80,
				override_cents: 0,
				spent_micros: 0,
				percent: 0,
				alert: false,
				exceeded: false,
				updated_by: 'admin',
				updated_at: '2026-12-01T00:00:00Z',
			},
		],
	},
}

const mock = (routes: MockRoutes) => mockApi({ ...BASE, ...routes })

const open = () =>
	renderAtPath(
		withQueryClient(<OrganizationPage />),
		'/settings/organization',
		['/audit/{-$tab}'],
	)

describe('OrganizationPage', () => {
	it('groups the organization, its members and its guardrails', async () => {
		mock({ [LIMIT]: { max_bytes: 10 * MIB } })
		setAuth({ accessToken: token(['matos-admin']) })
		await open()
		expect(
			screen.getByRole('heading', { name: 'Réglages', level: 1 }),
		).toBeTruthy()
		const organization = screen.getByRole('region', { name: 'Organisation' })
		expect(await within(organization).findByText('matos-demo')).toBeTruthy()
		expect(within(organization).getByText('Matos Demo')).toBeTruthy()
		expect(
			await screen.findByText("L'organisation Matos Demo. Réservé aux admins."),
		).toBeTruthy()
		const members = screen.getByRole('region', { name: 'Membres' })
		expect(await within(members).findByText('2 personnes')).toBeTruthy()
		const guardrails = screen.getByRole('region', { name: 'Garde-fous' })
		const budget = await within(guardrails).findByRole('link', {
			name: /Budget mensuel/,
		})
		expect(budget.getAttribute('href')).toBe('/audit/budgets')
		expect(budget.textContent).toMatch(/50/)
	})

	it('says when the members are reserved to admins', async () => {
		mock({
			[LIMIT]: { max_bytes: 10 * MIB },
			'GET /api/v1/members': {
				status: 403,
				body: { code: 'forbidden', message: 'x', status: 403 },
			},
		})
		setAuth({ accessToken: token([]) })
		await open()
		const members = screen.getByRole('region', { name: 'Membres' })
		expect(await within(members).findByText('Réservé aux admins')).toBeTruthy()
	})

	it('shows the limit in MiB and saves a new one in bytes', async () => {
		const fetchMock = mock({
			[LIMIT]: { max_bytes: 10 * MIB },
			[SET]: { max_bytes: 25 * MIB },
		})
		setAuth({ accessToken: token(['matos-admin']) })
		await open()
		const field = await screen.findByLabelText(
			'Taille maximale par fichier (Mio)',
		)
		await waitFor(() => expect((field as HTMLInputElement).value).toBe('10'))
		fireEvent.change(field, { target: { value: '25' } })
		fireEvent.click(screen.getByRole('button', { name: 'Enregistrer' }))
		await waitFor(() =>
			expect(
				jsonBody(fetchMock, 'PUT', '/api/v1/organization/attachment-limit'),
			).toEqual({
				max_bytes: 25 * MIB,
			}),
		)
		expect(await screen.findByText('Limite enregistrée')).toBeTruthy()
	})

	it('shows the value read-only to a member', async () => {
		mock({ [LIMIT]: { max_bytes: 10 * MIB } })
		setAuth({ accessToken: token([]) })
		await open()
		expect(await screen.findByText('10 Mio')).toBeTruthy()
		expect(
			screen.queryByLabelText('Taille maximale par fichier (Mio)'),
		).toBeNull()
		expect(screen.queryByRole('button', { name: 'Enregistrer' })).toBeNull()
	})

	it('falls back on read-only when the server answers 403', async () => {
		mock({
			[LIMIT]: { max_bytes: 10 * MIB },
			[SET]: {
				status: 403,
				body: { code: 'forbidden', message: 'x', status: 403 },
			},
		})
		setAuth({ accessToken: token(['matos-admin']) })
		await open()
		const field = await screen.findByLabelText(
			'Taille maximale par fichier (Mio)',
		)
		await waitFor(() => expect((field as HTMLInputElement).value).toBe('10'))
		fireEvent.change(field, { target: { value: '20' } })
		fireEvent.click(screen.getByRole('button', { name: 'Enregistrer' }))
		expect(
			await screen.findByText(
				'Seuls les administrateurs peuvent changer cette limite.',
			),
		).toBeTruthy()
		expect(screen.getByText('10 Mio')).toBeTruthy()
	})

	it('explains a refused value', async () => {
		mock({
			[LIMIT]: { max_bytes: 10 * MIB },
			[SET]: {
				status: 422,
				body: { code: 'invalid', message: 'x', status: 422 },
			},
		})
		setAuth({ accessToken: token(['matos-admin']) })
		await open()
		const field = await screen.findByLabelText(
			'Taille maximale par fichier (Mio)',
		)
		await waitFor(() => expect((field as HTMLInputElement).value).toBe('10'))
		fireEvent.change(field, { target: { value: '999' } })
		fireEvent.click(screen.getByRole('button', { name: 'Enregistrer' }))
		expect(
			await screen.findByText(
				'Valeur refusée : elle doit rester au-dessus de 0 et sous le plafond du déploiement.',
			),
		).toBeTruthy()
	})

	it('shows the budget converted to the organization currency', async () => {
		mock({
			[LIMIT]: { max_bytes: 10 * MIB },
			[CURRENCY]: { currency: 'EUR', usd_rate: 0.9 },
		})
		setAuth({ accessToken: token([]) })
		await open()
		const guardrails = screen.getByRole('region', { name: 'Garde-fous' })
		const budget = await within(guardrails).findByRole('link', {
			name: /Budget mensuel/,
		})
		await waitFor(() => expect(budget.textContent).toMatch(/45,00.€/))
	})

	it('saves the currency with its rate', async () => {
		const fetchMock = mock({
			[LIMIT]: { max_bytes: 10 * MIB },
			[CURRENCY]: { currency: 'USD', usd_rate: 1 },
			[SET_CURRENCY]: { currency: 'EUR', usd_rate: 0.9 },
		})
		setAuth({ accessToken: token(['matos-admin']) })
		await open()
		await screen.findByLabelText(/Taux de change/)
		await pickOption(screen.getByRole('combobox', { name: 'Devise' }), 'EUR')
		fireEvent.change(await screen.findByLabelText(/Taux de change/), {
			target: { value: '0,9' },
		})
		fireEvent.click(screen.getAllByRole('button', { name: 'Enregistrer' })[0])
		await waitFor(() =>
			expect(
				jsonBody(fetchMock, 'PUT', '/api/v1/organization/currency'),
			).toEqual({ currency: 'EUR', usd_rate: 0.9 }),
		)
		expect(await screen.findByText('Devise enregistrée')).toBeTruthy()
	})

	it('shows the currency read-only to a member', async () => {
		mock({
			[LIMIT]: { max_bytes: 10 * MIB },
			[CURRENCY]: { currency: 'EUR', usd_rate: 0.9 },
		})
		setAuth({ accessToken: token([]) })
		await open()
		expect(await screen.findByText('EUR · 1 USD = 0.9 EUR')).toBeTruthy()
		expect(screen.queryByLabelText(/Taux de change/)).toBeNull()
	})
})
