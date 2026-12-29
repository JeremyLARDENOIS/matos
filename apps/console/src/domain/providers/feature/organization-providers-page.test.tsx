import { screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, describe, expect, it, vi } from 'vitest'
import type { Schemas } from '#/api/api.client'
import { renderAtPath } from '#/components/layout/test-router'
import { OrganizationProvidersPage } from '#/domain/providers/feature/organization-providers-page'
import { clearAuth } from '#/store/auth.store'
import { mockApi, withQueryClient } from '#/test-utils/api-mock'
import { HARNESS_LIST, keyResponse } from '#/test-utils/harnesses'

const ASSIGNMENTS: Schemas.ModelAssignmentsResponse = {
	assignments: {
		extractor: { provider: 'anthropic', model: 'claude-haiku-5-5' },
		judge: { provider: 'anthropic', model: 'claude-haiku-5-5' },
		writer: { provider: 'anthropic', model: 'claude-sonnet-5-5' },
		embeddings: { provider: 'openai_compatible', model: 'bge-m3' },
		executor: 'claude-sonnet-5-5',
	},
}

const CATALOG: Schemas.ModelCatalogResponse = {
	errors: [],
	models: ['claude-haiku-5-5', 'claude-sonnet-5-5', 'claude-opus-5-5'].map(
		(id) => ({
			id,
			provider: 'anthropic' as const,
			key_ids: ['o1', 'o2'],
			display_name: id,
			capabilities: {
				chat: true,
				embeddings: false,
				ocr: false,
				transcription: false,
				image_input: false,
				pdf_input: false,
			},
		}),
	),
}

const ORG: Schemas.ProviderListResponse = {
	providers: [
		{
			kind: 'anthropic',
			strategy: 'priority',
			keys: [
				keyResponse('anthropic', { id: 'o1', label: 'Principale' }),
				keyResponse('anthropic', {
					id: 'o2',
					label: 'Secours',
					priority: 10,
					last_used_at: '2026-12-01T10:00:00Z',
				}),
			],
		},
	],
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

function calls(fetchMock: ReturnType<typeof mockApi>, method: string) {
	return fetchMock.mock.calls
		.filter(([, init]) => init?.method === method)
		.map(([url, init]) => ({
			path: new URL(String(url)).pathname,
			body: init?.body ? JSON.parse(String(init.body)) : undefined,
		}))
}

const step = (label: string) => screen.findByRole('button', { name: label })

const modelsOffered = () =>
	within(screen.getByRole('listbox'))
		.getAllByRole('option')
		.map((option) => option.textContent)

async function pick(
	user: ReturnType<typeof userEvent.setup>,
	label: RegExp,
	model: string,
) {
	await user.click(await screen.findByRole('button', { name: label }))
	await user.click(await screen.findByRole('option', { name: model }))
}

afterEach(() => {
	vi.unstubAllGlobals()
	clearAuth()
})

describe('OrganizationProvidersPage', () => {
	const PERSO: Schemas.UserProviderListResponse = {
		providers: [
			{
				kind: 'anthropic',
				strategy: 'priority',
				default_model: null,
				is_default: false,
				keys: [
					keyResponse('anthropic', {
						id: 'p1',
						label: 'Perso',
						auth: 'subscription',
					}),
				],
			},
		],
	}
	const BOTH = {
		'GET /api/v1/providers': ORG,
		'GET /api/v1/me/providers': PERSO,
	}

	async function fillAnthropic(user: ReturnType<typeof userEvent.setup>) {
		await user.click(
			await screen.findByRole('button', { name: 'Ajouter un fournisseur' }),
		)
		const dialog = await screen.findByRole('dialog')
		await user.type(within(dialog).getByLabelText('Nom'), 'Nouveau')
		await user.type(within(dialog).getByLabelText('Clé API'), 'sk-ant-api03-x')
		return dialog
	}

	it('lists the providers of the organization and mine together', async () => {
		await open(BOTH)
		const section = await screen.findByRole('region', { name: 'Fournisseurs' })
		await within(section).findByRole('listitem', { name: 'Perso' })
		expect(
			within(section)
				.getAllByRole('listitem', { name: /Principale|Secours|Perso/ })
				.map((row) => [
					row.getAttribute('aria-label'),
					within(row).getByText(/^(Organisation|Personnel)$/).textContent,
				]),
		).toEqual([
			['Principale', 'Organisation'],
			['Secours', 'Organisation'],
			['Perso', 'Personnel'],
		])
	})

	it('lets an admin choose who a new provider serves', async () => {
		const user = userEvent.setup()
		const fetchMock = await open({
			...BOTH,
			'POST /api/v1/providers/anthropic/keys': {
				status: 201,
				body: keyResponse('anthropic'),
			},
			'POST /api/v1/me/providers/anthropic/keys': {
				status: 201,
				body: keyResponse('anthropic'),
			},
		})
		for (const scope of ['Organisation', 'Personnel']) {
			const dialog = await fillAnthropic(user)
			await user.click(within(dialog).getByRole('radio', { name: scope }))
			await user.click(
				within(dialog).getByRole('button', { name: 'Enregistrer' }),
			)
			await vi.waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
		}
		const body = { label: 'Nouveau', api_key: 'sk-ant-api03-x' }
		expect(calls(fetchMock, 'POST')).toEqual([
			{ path: '/api/v1/providers/anthropic/keys', body },
			{ path: '/api/v1/me/providers/anthropic/keys', body },
		])
	})

	it('changes and deletes a provider of the organization', async () => {
		const user = userEvent.setup()
		const fetchMock = await open({
			...BOTH,
			'PATCH /api/v1/providers/keys/o2': keyResponse('anthropic'),
			'DELETE /api/v1/providers/keys/o1': { status: 204, body: undefined },
		})
		await user.click(
			await screen.findByRole('switch', { name: 'Activer Secours' }),
		)
		await user.click(
			screen.getByRole('button', { name: 'Actions pour Principale' }),
		)
		await user.click(await screen.findByRole('menuitem', { name: 'Supprimer' }))
		await user.click(
			within(await screen.findByRole('alertdialog')).getByRole('button', {
				name: 'Supprimer',
			}),
		)
		expect(await screen.findByText('Fournisseur supprimé')).toBeTruthy()
		expect(calls(fetchMock, 'PATCH')[0]).toEqual({
			path: '/api/v1/providers/keys/o2',
			body: { enabled: false },
		})
		expect(calls(fetchMock, 'DELETE')).toHaveLength(1)
	})

	it('lets a member manage and add personal providers only', async () => {
		const user = userEvent.setup()
		const fetchMock = await open(
			{
				...BOTH,
				'POST /api/v1/me/providers/anthropic/keys': {
					status: 201,
					body: keyResponse('anthropic'),
				},
			},
			false,
		)
		await screen.findByRole('listitem', { name: 'Perso' })
		expect(
			screen.getAllByRole('switch').map((el) => el.getAttribute('aria-label')),
		).toEqual(['Activer Perso'])
		expect(screen.queryByText('Réglages avancés')).toBeNull()
		const dialog = await fillAnthropic(user)
		expect(
			within(dialog).queryByRole('radiogroup', { name: 'Portée' }),
		).toBeNull()
		await user.click(
			within(dialog).getByRole('button', { name: 'Enregistrer' }),
		)
		expect(await screen.findByText('Fournisseur ajouté')).toBeTruthy()
		expect(calls(fetchMock, 'POST')[0]?.path).toBe(
			'/api/v1/me/providers/anthropic/keys',
		)
	})

	it('shows the roles read-only for a member', async () => {
		await open(
			{
				'GET /api/v1/providers': ORG,
				'GET /api/v1/model-assignments': ASSIGNMENTS,
			},
			false,
		)
		expect(await screen.findByRole('heading', { name: 'Modèles' })).toBeTruthy()
		const roles = screen.getByRole('region', { name: 'Étapes' })
		expect(await within(roles).findAllByText('claude-sonnet-5-5')).toHaveLength(
			2,
		)
		expect(within(roles).getByText('bge-m3')).toBeTruthy()
		expect(within(roles).getByText('Local')).toBeTruthy()
		expect(within(roles).getAllByText('Comme le Rédacteur')).toHaveLength(2)
		expect(within(roles).queryByRole('button')).toBeNull()
		expect(within(roles).getByText(/Seuls les admins/)).toBeTruthy()
	})

	it('presents the steps as settings, not as agents', async () => {
		await open({
			'GET /api/v1/providers': ORG,
			'GET /api/v1/model-assignments': ASSIGNMENTS,
			'GET /api/v1/models': CATALOG,
		})
		const steps = await screen.findByRole('region', { name: 'Étapes' })
		const meeting = await within(steps).findByRole('region', {
			name: 'De la réunion à la tâche',
		})
		expect(within(meeting).getAllByRole('listitem')).toHaveLength(5)
		expect(within(meeting).getByText(/Extrait le texte d'un PDF/)).toBeTruthy()
		const writer = within(meeting)
			.getByText('Rédacteur')
			.closest('li') as HTMLElement
		expect(
			within(writer).getByRole('button', {
				name: 'Rédacteur, modèle : Claude Sonnet 5.5, Anthropic',
			}),
		).toBeTruthy()
		expect(
			within(writer).getByRole('button', {
				name: 'Rédacteur, modèle de repli : Aucun repli',
			}),
		).toBeTruthy()
		expect(steps.textContent).not.toMatch(/agent/i)
	})

	it('lets an admin change the model of a role and saves every role', async () => {
		const user = userEvent.setup()
		const fetchMock = await open({
			'GET /api/v1/providers': ORG,
			'GET /api/v1/model-assignments': ASSIGNMENTS,
			'GET /api/v1/models': CATALOG,
			'PUT /api/v1/model-assignments': ASSIGNMENTS,
		})
		await pick(user, /^Rédacteur, modèle :/, 'Claude Opus 5.5')
		await user.click(screen.getByRole('button', { name: 'Enregistrer' }))
		expect(await screen.findByText('Modèles enregistrés')).toBeTruthy()
		expect(calls(fetchMock, 'PUT')).toEqual([
			{
				path: '/api/v1/model-assignments',
				body: {
					extractor: { provider: 'anthropic', model: 'claude-haiku-5-5' },
					judge: { provider: 'anthropic', model: 'claude-haiku-5-5' },
					writer: {
						provider: 'anthropic',
						model: 'claude-opus-5-5',
						key_id: 'o1',
					},
					embeddings: { provider: 'openai_compatible', model: 'bge-m3' },
					captain: null,
					integrator: null,
					reader: null,
					router: null,
					transcriber: null,
					executor: 'claude-sonnet-5-5',
				},
			},
		])
	})

	it('offers the sticky and most-remaining strategies', async () => {
		const user = userEvent.setup()
		const fetchMock = await open({
			'GET /api/v1/providers': ORG,
			'PUT /api/v1/providers/anthropic/routing': {
				status: 204,
				body: undefined,
			},
		})
		const select = await screen.findByLabelText(
			'Stratégie Anthropic · organisation',
		)
		await user.selectOptions(select, 'sticky')
		await user.selectOptions(select, 'most_remaining')
		await vi.waitFor(() => expect(calls(fetchMock, 'PUT')).toHaveLength(2))
		expect(calls(fetchMock, 'PUT').map((call) => call.body)).toEqual([
			{ strategy: 'sticky' },
			{ strategy: 'most_remaining' },
		])
	})

	it('lets an admin pick a fallback model per chat role and saves the chain', async () => {
		const user = userEvent.setup()
		const fetchMock = await open({
			'GET /api/v1/providers': ORG,
			'GET /api/v1/model-assignments': ASSIGNMENTS,
			'GET /api/v1/models': CATALOG,
			'PUT /api/v1/model-assignments': ASSIGNMENTS,
		})
		await pick(user, /^Rédacteur, modèle de repli :/, 'Claude Opus 5.5')
		expect(
			screen.queryByRole('button', { name: /^Recherche, modèle de repli/ }),
		).toBeNull()
		await user.click(screen.getByRole('button', { name: 'Enregistrer' }))
		expect(await screen.findByText('Modèles enregistrés')).toBeTruthy()
		expect(calls(fetchMock, 'PUT')[0]?.body.fallbacks).toEqual({
			writer: [
				{ provider: 'anthropic', model: 'claude-opus-5-5', key_id: 'o1' },
			],
		})
	})

	it('offers the models of a personal provider and says whom it serves', async () => {
		const user = userEvent.setup()
		const embedder = {
			...CATALOG.models[0],
			id: 'text-embedding-4',
			provider: 'openai' as const,
			key_ids: ['key-openai'],
			capabilities: {
				chat: false,
				embeddings: true,
				ocr: false,
				transcription: false,
				image_input: false,
				pdf_input: false,
			},
		} as Schemas.ModelResponse
		const mine = PERSO.providers[0] as Schemas.UserProviderGroupResponse
		await open({
			'GET /api/v1/providers': { providers: [] },
			'GET /api/v1/me/providers': {
				providers: [
					{
						...mine,
						keys: [keyResponse('anthropic', { id: 'o1', label: 'Perso' })],
					},
					{ ...mine, kind: 'openai', keys: [keyResponse('openai', {})] },
				],
			},
			'GET /api/v1/model-assignments': { assignments: null },
			'GET /api/v1/models': {
				...CATALOG,
				models: [...CATALOG.models, embedder],
			},
		})
		await pick(user, /^Extracteur, modèle :/, 'Claude Opus 5.5')
		const extractor = await step('Extracteur, modèle : Claude Opus 5.5, Perso')
		expect(
			within(extractor.closest('li') as HTMLElement).getByText(
				/Personnel : sert seulement ce que tu lances/,
			),
		).toBeTruthy()
		await user.click(await step('Recherche, modèle : Choisir un modèle'))
		expect(screen.queryByRole('option')).toBeNull()
		expect(
			screen.getByText('Aucun fournisseur ne propose de modèle ici'),
		).toBeTruthy()
		await user.keyboard('{Escape}')
		expect(
			screen.getByText(/^Choisis un modèle pour : .*Recherche/),
		).toBeTruthy()
	})

	it('hides the models of providers without a key, except the saved choice', async () => {
		const user = userEvent.setup()
		const openai = CATALOG.models.slice(0, 1).map((model) => ({
			...model,
			id: 'gpt-6-mini',
			provider: 'openai' as const,
			key_ids: ['key-openai'],
		}))
		await open({
			'GET /api/v1/providers': ORG,
			'GET /api/v1/me/providers': { providers: [] },
			'GET /api/v1/harnesses': HARNESS_LIST,
			'GET /api/v1/model-assignments': {
				assignments: {
					...ASSIGNMENTS.assignments,
					writer: { provider: 'openai', model: 'gpt-6-sol' },
					executor: 'devstral-2',
				},
			},
			'GET /api/v1/models': {
				...CATALOG,
				models: [...CATALOG.models, ...openai],
			},
		})
		await user.click(await step('Rédacteur, modèle : GPT-6 Sol, Indisponible'))
		expect(modelsOffered()).toEqual(['GPT-6 Sol'])
		await user.click(screen.getByRole('button', { name: /^Principale/ }))
		expect(modelsOffered()).toEqual([
			'Claude Haiku 5.5',
			'Claude Sonnet 5.5',
			'Claude Opus 5.5',
		])
		await user.keyboard('{Escape}')
		await user.click(await step('Rédacteur, modèle de repli : Aucun repli'))
		expect(screen.queryByRole('button', { name: 'OpenAI' })).toBeNull()
		await user.keyboard('{Escape}')
		await user.click(await step('Exécutant, modèle : Devstral 2, Indisponible'))
		expect(modelsOffered()).toEqual(['Devstral 2'])
		await user.click(
			screen.getByRole('button', { name: 'Modèle par défaut du harnais' }),
		)
		expect(
			await step('Exécutant, modèle : Modèle par défaut du harnais'),
		).toBeTruthy()
		expect(
			await step('Recherche, modèle : Bge M3, Compatible OpenAI'),
		).toBeTruthy()
		expect(screen.getAllByText('Aucune clé pour ce fournisseur')).toHaveLength(
			1,
		)
	})

	it('shows a refused save and lets the admin cancel', async () => {
		const user = userEvent.setup()
		await open({
			'GET /api/v1/providers': ORG,
			'GET /api/v1/model-assignments': ASSIGNMENTS,
			'GET /api/v1/models': CATALOG,
			'PUT /api/v1/model-assignments': {
				status: 422,
				body: { code: 'invalid', message: 'bad', status: 422 },
			},
		})
		await pick(user, /^Rédacteur, modèle :/, 'Claude Opus 5.5')
		await user.click(screen.getByRole('button', { name: 'Enregistrer' }))
		expect(await screen.findByText(/Choix refusé/)).toBeTruthy()
		await user.click(screen.getByRole('button', { name: 'Annuler' }))
		expect(
			await step('Rédacteur, modèle : Claude Sonnet 5.5, Anthropic'),
		).toBeTruthy()
		expect(screen.queryByRole('button', { name: 'Enregistrer' })).toBeNull()
	})

	it('says when the roles cannot be loaded', async () => {
		await open({
			'GET /api/v1/providers': ORG,
			'GET /api/v1/model-assignments': {
				status: 500,
				body: { code: 'boom', message: 'boom', status: 500 },
			},
		})
		expect(
			await screen.findByText('Impossible de charger les modèles des étapes.'),
		).toBeTruthy()
	})
})
