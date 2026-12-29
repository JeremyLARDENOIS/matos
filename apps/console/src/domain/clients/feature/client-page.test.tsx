import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { renderAtPath } from '#/components/layout/test-router'
import { ClientPage } from '#/domain/clients/feature/client-page'
import { clearAuth } from '#/store/auth.store'
import { mockApi, withQueryClient } from '#/test-utils/api-mock'

const CLIENT = {
	id: 'c1',
	name: 'Acme',
	aliases: ['ACME SA'],
	notes: 'VIP',
	archived: false,
	created_at: '2026-11-01T00:00:00Z',
	updated_at: '2026-11-01T00:00:00Z',
	created_by: 'u',
}

const DETAIL = {
	client: CLIENT,
	projects: [
		{
			id: 'p1',
			name: 'Site vitrine',
			repository: 'acme/site',
			description: '',
			aliases: [],
			archived: false,
			created_at: '2026-11-01T00:00:00Z',
			updated_at: '2026-11-01T00:00:00Z',
			created_by: 'u',
		},
	],
	cards: [
		{ column: 'todo', cards: 4 },
		{ column: 'in_progress', cards: 2 },
		{ column: 'done', cards: 7 },
	],
}

afterEach(() => {
	vi.unstubAllGlobals()
	clearAuth()
})

async function renderPage() {
	return renderAtPath(withQueryClient(<ClientPage clientId="c1" />), '/clients')
}

describe('ClientPage', () => {
	it('shows the projects and the card counts per column', async () => {
		mockApi({ 'GET /api/v1/clients/c1': DETAIL })
		await renderPage()
		expect(await screen.findByRole('heading', { name: 'Acme' })).toBeTruthy()
		expect(screen.getByText('ACME SA')).toBeTruthy()
		expect(screen.getByText('VIP')).toBeTruthy()
		expect(screen.getByText('Site vitrine')).toBeTruthy()
		expect(screen.getByText('À faire').nextElementSibling?.textContent).toBe(
			'4',
		)
		expect(screen.getByText('Terminées').nextElementSibling?.textContent).toBe(
			'7',
		)
	})

	it('patches only the edited fields', async () => {
		const fetchMock = mockApi({
			'GET /api/v1/clients/c1': DETAIL,
			'PATCH /api/v1/clients/c1': { ...CLIENT, name: 'Acme Corp' },
		})
		await renderPage()
		await screen.findByRole('heading', { name: 'Acme' })
		await userEvent.click(screen.getByRole('button', { name: 'Modifier' }))
		const dialog = await screen.findByRole('dialog')
		const name = within(dialog).getByLabelText('Nom')
		await userEvent.clear(name)
		await userEvent.type(name, 'Acme Corp')
		await userEvent.click(
			within(dialog).getByRole('button', { name: 'Enregistrer' }),
		)
		await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
		const patch = fetchMock.mock.calls.find(
			([, init]) => init?.method === 'PATCH',
		)
		expect(JSON.parse(String(patch?.[1]?.body))).toEqual({ name: 'Acme Corp' })
	})

	it('archives the client with PATCH archived', async () => {
		const fetchMock = mockApi({
			'GET /api/v1/clients/c1': DETAIL,
			'PATCH /api/v1/clients/c1': { ...CLIENT, archived: true },
		})
		await renderPage()
		await screen.findByRole('heading', { name: 'Acme' })
		await userEvent.click(screen.getByRole('button', { name: 'Archiver' }))
		await waitFor(() => {
			const patch = fetchMock.mock.calls.find(
				([, init]) => init?.method === 'PATCH',
			)
			expect(JSON.parse(String(patch?.[1]?.body))).toEqual({ archived: true })
		})
	})

	it('lists the integration instances of the client without any secret', async () => {
		mockApi({
			'GET /api/v1/clients/c1': DETAIL,
			'GET /api/v1/clients/c1/integrations': {
				items: [
					{
						id: 'i1',
						client_id: 'c1',
						kind: 'odoo_json2',
						name: 'Odoo prod',
						environment: 'production',
						base_url: 'https://acme.odoo.com',
						database: null,
						login: null,
						secret_preview: '…c3d4',
						server_version: '19.0',
						checked_at: null,
						created_by: 'u',
						created_at: '2026-11-01T00:00:00Z',
						updated_at: '2026-11-01T00:00:00Z',
						archived_at: null,
					},
				],
			},
		})
		await renderPage()
		expect(
			await screen.findByRole('heading', { name: 'Intégrations' }),
		).toBeTruthy()
		expect(await screen.findByText('Odoo prod')).toBeTruthy()
		expect(screen.getByText('https://acme.odoo.com')).toBeTruthy()
		expect(screen.getByText('…c3d4')).toBeTruthy()
	})
})
