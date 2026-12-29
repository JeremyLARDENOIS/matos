import { screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, describe, expect, it, vi } from 'vitest'
import type { Schemas } from '#/api/api.client'
import { renderAtPath } from '#/components/layout/test-router'
import { OrganizationProvidersPage } from '#/domain/providers/feature/organization-providers-page'
import { clearAuth } from '#/store/auth.store'
import { mockApi, withQueryClient } from '#/test-utils/api-mock'
import { keyResponse } from '#/test-utils/harnesses'

const capabilities = {
	chat: true,
	embeddings: false,
	ocr: false,
	transcription: false,
	image_input: false,
	pdf_input: false,
}

const CATALOG: Schemas.ModelCatalogResponse = {
	errors: [],
	models: [
		{
			id: 'claude-haiku-5-5',
			provider: 'anthropic',
			key_ids: ['key-anthropic'],
			display_name: 'Haiku',
			capabilities,
			price: {
				custom: false,
				input_per_mtok_micros: 1_000_000,
				output_per_mtok_micros: 5_000_000,
			},
		},
		{
			id: 'claude-sonnet-5-5',
			provider: 'anthropic',
			key_ids: ['key-anthropic'],
			display_name: 'Sonnet',
			capabilities,
			price: {
				custom: true,
				input_per_mtok_micros: 2_500_000,
				output_per_mtok_micros: 11_000_000,
			},
		},
	],
}

const ORG: Schemas.ProviderListResponse = {
	providers: [
		{
			kind: 'anthropic',
			strategy: 'priority',
			keys: [keyResponse('anthropic', { id: 'o1', label: 'Principale' })],
		},
	],
}

const SAVED: Schemas.ModelPriceResponse = {
	provider: 'anthropic',
	model: 'claude-haiku-5-5',
	price: {
		custom: true,
		input_per_mtok_micros: 1_500_000,
		output_per_mtok_micros: 7_000_000,
	},
	updated_by: 'admin',
	updated_at: '2026-12-20T10:00:00Z',
}

function adminToken() {
	const payload = btoa(
		JSON.stringify({ realm_access: { roles: ['matos-admin'] } }),
	)
	return `h.${payload}.s`
}

async function open(routes: Parameters<typeof mockApi>[0], admin = true) {
	const fetchMock = mockApi(routes)
	if (admin) {
		const { setAuth } = await import('#/store/auth.store')
		setAuth({ accessToken: adminToken(), isAuthenticated: true })
	}
	await renderAtPath(
		withQueryClient(<OrganizationProvidersPage />),
		'/settings/providers',
	)
	return fetchMock
}

const patches = (fetchMock: ReturnType<typeof mockApi>) =>
	fetchMock.mock.calls
		.filter(([, init]) => init?.method === 'PATCH')
		.map(([url, init]) => ({
			path: new URL(String(url)).pathname,
			body: JSON.parse(String(init?.body)),
		}))

afterEach(() => {
	vi.unstubAllGlobals()
	clearAuth()
})

describe('model prices', () => {
	it('lists the price of each chat model and marks the custom ones', async () => {
		await open({
			'GET /api/v1/providers': ORG,
			'GET /api/v1/models': CATALOG,
		})
		const section = await screen.findByRole('region', {
			name: 'Prix des modèles',
		})
		const haiku = (
			await within(section).findByText('claude-haiku-5-5')
		).closest('li') as HTMLElement
		expect(
			within(haiku).getByText(/\$1\.00 \/ M|1,00 \$US \/ M|1,00 \$ \/ M/),
		).toBeTruthy()
		expect(within(haiku).queryByText('Personnalisé')).toBeNull()
		const sonnet = within(section)
			.getByText('claude-sonnet-5-5')
			.closest('li') as HTMLElement
		expect(within(sonnet).getByText('Personnalisé')).toBeTruthy()
	})

	it('lets an admin edit the input and output price and sends them in USD micros', async () => {
		const user = userEvent.setup()
		const fetchMock = await open({
			'GET /api/v1/providers': ORG,
			'GET /api/v1/models': CATALOG,
			'PATCH /api/v1/models/price': SAVED,
		})
		await user.click(
			await screen.findByRole('button', {
				name: 'Modifier le prix : claude-haiku-5-5',
			}),
		)
		const input = screen.getByRole('textbox', {
			name: "Prix d'entrée par million de jetons : claude-haiku-5-5",
		})
		const output = screen.getByRole('textbox', {
			name: 'Prix de sortie par million de jetons : claude-haiku-5-5',
		})
		await user.clear(input)
		await user.type(input, '1,5')
		await user.clear(output)
		await user.type(output, '7')
		await user.click(
			within(
				screen.getByRole('form', {
					name: 'Modifier le prix : claude-haiku-5-5',
				}),
			).getByRole('button', { name: 'Enregistrer' }),
		)
		await vi.waitFor(() => expect(patches(fetchMock)).toHaveLength(1))
		expect(patches(fetchMock)[0]).toEqual({
			path: '/api/v1/models/price',
			body: {
				provider: 'anthropic',
				model: 'claude-haiku-5-5',
				input_per_mtok_micros: 1_500_000,
				output_per_mtok_micros: 7_000_000,
			},
		})
	})

	it('refuses an invalid price without calling the API', async () => {
		const user = userEvent.setup()
		const fetchMock = await open({
			'GET /api/v1/providers': ORG,
			'GET /api/v1/models': CATALOG,
		})
		await user.click(
			await screen.findByRole('button', {
				name: 'Modifier le prix : claude-haiku-5-5',
			}),
		)
		await user.clear(
			screen.getByRole('textbox', {
				name: "Prix d'entrée par million de jetons : claude-haiku-5-5",
			}),
		)
		await user.click(
			within(
				screen.getByRole('form', {
					name: 'Modifier le prix : claude-haiku-5-5',
				}),
			).getByRole('button', { name: 'Enregistrer' }),
		)
		expect(
			await screen.findByText(/Prix invalide pour claude-haiku-5-5/),
		).toBeTruthy()
		expect(patches(fetchMock)).toHaveLength(0)
	})

	it('says when the server refuses the price', async () => {
		const user = userEvent.setup()
		await open({
			'GET /api/v1/providers': ORG,
			'GET /api/v1/models': CATALOG,
			'PATCH /api/v1/models/price': {
				status: 403,
				body: { code: 'forbidden', message: 'forbidden', status: 403 },
			},
		})
		await user.click(
			await screen.findByRole('button', {
				name: 'Modifier le prix : claude-haiku-5-5',
			}),
		)
		await user.click(
			within(
				screen.getByRole('form', {
					name: 'Modifier le prix : claude-haiku-5-5',
				}),
			).getByRole('button', { name: 'Enregistrer' }),
		)
		expect(
			await screen.findByText(
				'Seuls les administrateurs de Matos peuvent changer un prix.',
			),
		).toBeTruthy()
	})

	it('hides the prices from a member', async () => {
		await open(
			{ 'GET /api/v1/providers': ORG, 'GET /api/v1/models': CATALOG },
			false,
		)
		await screen.findByRole('region', { name: 'Fournisseurs' })
		expect(
			screen.queryByRole('region', { name: 'Prix des modèles' }),
		).toBeNull()
	})
})
