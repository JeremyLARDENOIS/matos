import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { renderAtPath } from '#/components/layout/test-router'
import { ClientsPage } from '#/domain/clients/feature/clients-page'
import { clearAuth } from '#/store/auth.store'
import { mockApi, withQueryClient } from '#/test-utils/api-mock'

const client = (
	id: string,
	name: string,
	extra: Record<string, unknown> = {},
) => ({
	id,
	name,
	aliases: [],
	notes: '',
	archived: false,
	created_at: '2026-11-01T00:00:00Z',
	updated_at: '2026-11-01T00:00:00Z',
	created_by: 'u',
	...extra,
})

const BASE = {
	'GET /api/v1/clients': {
		items: [
			{
				client: client('c1', 'Acme', { aliases: ['ACME SA'], notes: 'VIP' }),
				open_cards: 3,
				project_count: 2,
			},
			{ client: client('c2', 'Globex'), open_cards: 0, project_count: 1 },
		],
	},
}

afterEach(() => {
	vi.unstubAllGlobals()
	clearAuth()
})

async function renderPage() {
	return renderAtPath(withQueryClient(<ClientsPage />), '/clients', [
		'/clients/$clientId',
	])
}

const listUrls = (fetchMock: ReturnType<typeof mockApi>) =>
	fetchMock.mock.calls
		.map(([url, init]) => ({ url: new URL(String(url)), init }))
		.filter(
			({ url, init }) =>
				url.pathname === '/api/v1/clients' && (init?.method ?? 'GET') === 'GET',
		)
		.map(({ url }) => url)

describe('ClientsPage', () => {
	it('lists the clients with their counts', async () => {
		mockApi(BASE)
		await renderPage()
		expect(await screen.findByText('Acme')).toBeTruthy()
		expect(screen.getByRole('heading', { name: 'Clients' })).toBeTruthy()
		expect(screen.getByText('2 clients actifs')).toBeTruthy()
		expect(screen.getAllByRole('article')).toHaveLength(2)
		expect(screen.getByText('ACME SA')).toBeTruthy()
		expect(screen.getByText(/2 projets/)).toBeTruthy()
		expect(screen.getByText(/3 ouvertes/)).toBeTruthy()
		expect(screen.getByText(/0 ouverte$/)).toBeTruthy()
	})

	it('shows an empty state and an error state', async () => {
		mockApi({ 'GET /api/v1/clients': { items: [] } })
		const first = await renderPage()
		expect(await screen.findByText('Aucun client')).toBeTruthy()
		first.unmount()
		mockApi({
			'GET /api/v1/clients': {
				status: 500,
				body: { code: 'x', message: 'x', status: 500 },
			},
		})
		await renderPage()
		expect(
			await screen.findByText('Impossible de charger les clients.'),
		).toBeTruthy()
	})

	it('sends q when searching and archived=true with the toggle', async () => {
		const fetchMock = mockApi(BASE)
		await renderPage()
		await screen.findByText('Acme')
		expect(listUrls(fetchMock)[0]?.search).toBe('')
		await userEvent.type(screen.getByLabelText('Rechercher un client'), 'glo')
		await waitFor(() =>
			expect(listUrls(fetchMock).some((url) => url.search === '?q=glo')).toBe(
				true,
			),
		)
		await userEvent.click(
			screen.getByRole('button', { name: 'Voir les archivés' }),
		)
		await waitFor(() =>
			expect(
				listUrls(fetchMock).some(
					(url) => url.searchParams.get('archived') === 'true',
				),
			).toBe(true),
		)
	})

	it('creates a client with an idempotency key and refreshes the list', async () => {
		const fetchMock = mockApi({
			...BASE,
			'POST /api/v1/clients': { status: 201, body: client('c3', 'Initech') },
		})
		await renderPage()
		await screen.findByText('Acme')
		await userEvent.click(
			screen.getByRole('button', { name: 'Nouveau client' }),
		)
		const dialog = await screen.findByRole('dialog')
		await userEvent.click(
			within(dialog).getByRole('button', { name: 'Créer le client' }),
		)
		expect(within(dialog).getByText('Donne un nom au client')).toBeTruthy()
		await userEvent.type(within(dialog).getByLabelText('Nom'), ' Initech ')
		await userEvent.type(
			within(dialog).getByLabelText('Alias'),
			'Initech SA{Enter}',
		)
		await userEvent.type(within(dialog).getByLabelText('Notes'), 'Note')
		await userEvent.click(
			within(dialog).getByRole('button', { name: 'Créer le client' }),
		)
		await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
		const post = fetchMock.mock.calls.find(
			([, init]) => init?.method === 'POST',
		)
		expect(JSON.parse(String(post?.[1]?.body))).toEqual({
			name: 'Initech',
			aliases: ['Initech SA'],
			notes: 'Note',
		})
		const headers = new Headers(post?.[1]?.headers)
		expect(headers.get('Idempotency-Key')).toBeTruthy()
		expect(listUrls(fetchMock).length).toBeGreaterThan(1)
	})

	it('reports a duplicate name returned by the API', async () => {
		mockApi({
			...BASE,
			'POST /api/v1/clients': {
				status: 409,
				body: { code: 'conflict', message: 'dup', status: 409 },
			},
		})
		await renderPage()
		await screen.findByText('Acme')
		await userEvent.click(
			screen.getByRole('button', { name: 'Nouveau client' }),
		)
		const dialog = await screen.findByRole('dialog')
		await userEvent.type(within(dialog).getByLabelText('Nom'), 'Acme')
		await userEvent.click(
			within(dialog).getByRole('button', { name: 'Créer le client' }),
		)
		expect(
			await within(dialog).findByText('Un client porte déjà ce nom.'),
		).toBeTruthy()
	})

	it('shows a message when an agent session is refused', async () => {
		mockApi({
			...BASE,
			'POST /api/v1/clients': {
				status: 403,
				body: { code: 'forbidden', message: 'no', status: 403 },
			},
		})
		await renderPage()
		await screen.findByText('Acme')
		await userEvent.click(
			screen.getByRole('button', { name: 'Nouveau client' }),
		)
		const dialog = await screen.findByRole('dialog')
		await userEvent.type(within(dialog).getByLabelText('Nom'), 'Nouveau')
		await userEvent.click(
			within(dialog).getByRole('button', { name: 'Créer le client' }),
		)
		expect(
			await within(dialog).findByText(
				"Tu n'as pas le droit de modifier les clients.",
			),
		).toBeTruthy()
	})

	it('archives a client with PATCH archived', async () => {
		const fetchMock = mockApi({
			...BASE,
			'PATCH /api/v1/clients/c2': client('c2', 'Globex', { archived: true }),
		})
		await renderPage()
		await screen.findByText('Globex')
		const article = screen.getByText('Globex').closest('article') as HTMLElement
		await userEvent.click(
			within(article).getByRole('button', { name: 'Archiver' }),
		)
		await waitFor(() => {
			const patch = fetchMock.mock.calls.find(
				([, init]) => init?.method === 'PATCH',
			)
			expect(JSON.parse(String(patch?.[1]?.body))).toEqual({ archived: true })
		})
	})
})
