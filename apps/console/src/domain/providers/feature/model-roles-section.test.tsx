import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, describe, expect, it, vi } from 'vitest'
import type { Schemas } from '#/api/api.client'
import { renderAtPath } from '#/components/layout/test-router'
import { OrganizationProvidersPage } from '#/domain/providers/feature/organization-providers-page'
import { clearAuth } from '#/store/auth.store'
import { mockApi, withQueryClient } from '#/test-utils/api-mock'
import { HARNESS_LIST, keyResponse } from '#/test-utils/harnesses'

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
			key_ids: ['o1', 'api', 'token'],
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
			key_ids: ['o1', 'api', 'token'],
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

const WITH_EMBEDDINGS: Schemas.ModelCatalogResponse = {
	errors: [],
	models: [
		...CATALOG.models,
		{
			id: 'mistral-embed',
			provider: 'mistral',
			key_ids: ['key-mistral'],
			display_name: 'Mistral Embed',
			capabilities: { ...capabilities, chat: false, embeddings: true },
			price: {
				custom: false,
				input_per_mtok_micros: 100_000,
				output_per_mtok_micros: 0,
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

const puts = (fetchMock: ReturnType<typeof mockApi>) =>
	fetchMock.mock.calls
		.filter(([, init]) => init?.method === 'PUT')
		.map(([, init]) => JSON.parse(String(init?.body)))

afterEach(() => {
	vi.unstubAllGlobals()
	clearAuth()
})

describe('steps that read a file', () => {
	const file = (
		id: string,
		extra: Partial<Schemas.CapabilitiesResponse>,
	): Schemas.ModelResponse => ({
		id,
		provider: 'mistral',
		key_ids: ['key-mistral'],
		display_name: id,
		capabilities: { ...capabilities, chat: false, ...extra },
	})
	const openStep = async (label: string, withMistral: boolean) => {
		const user = userEvent.setup()
		await open({
			'GET /api/v1/providers': {
				providers: [
					...ORG.providers,
					...(withMistral
						? [
								{
									kind: 'mistral' as const,
									strategy: 'priority' as const,
									keys: [keyResponse('mistral')],
								},
							]
						: []),
				],
			},
			'GET /api/v1/models': {
				errors: [],
				models: [
					...CATALOG.models.map((model) => ({
						...model,
						capabilities: {
							...capabilities,
							image_input: true,
							pdf_input: true,
						},
					})),
					...(withMistral
						? [
								file('voxtral-mini-latest', { transcription: true }),
								file('mistral-ocr-latest', { ocr: true, pdf_input: true }),
							]
						: []),
				],
			},
			'GET /api/v1/model-assignments': { assignments: null },
		})
		const step = (await screen.findByText(label)).closest('li') as HTMLElement
		await user.click(within(step).getByRole('button'))
		return step
	}

	it('leaves out a provider that cannot transcribe', async () => {
		const step = await openStep('Transcripteur', false)
		expect(within(step).getByText(/Demande :/).textContent).toBe(
			'Demande : Audio',
		)
		expect(
			await screen.findByText('Aucun fournisseur ne propose de modèle ici'),
		).toBeTruthy()
		expect(screen.queryByRole('option')).toBeNull()
	})

	it('offers the tagged model of a provider that serves the step', async () => {
		await openStep('Lecteur', true)
		const option = await screen.findByRole('option', {
			name: 'Mistral Ocr Latest, lit aussi : PDF',
		})
		expect(option.hasAttribute('disabled')).toBe(false)
	})
})

describe('suggested role models', () => {
	it('prefills the roles of a fresh organization from the catalog prices', async () => {
		const user = userEvent.setup()
		const fetchMock = await open({
			'GET /api/v1/providers': {
				providers: [
					...ORG.providers,
					{
						kind: 'mistral',
						strategy: 'priority',
						keys: [keyResponse('mistral')],
					},
				],
			},
			'GET /api/v1/models': WITH_EMBEDDINGS,
			'GET /api/v1/model-assignments': { assignments: null },
			'PUT /api/v1/model-assignments': { assignments: null },
		})
		const section = await screen.findByRole('region', {
			name: 'Étapes',
		})
		const judge = (await within(section).findByText('Juge')).closest(
			'li',
		) as HTMLElement
		expect(await within(judge).findByText('Suggéré')).toBeTruthy()
		expect(
			within(judge).getByRole('button', {
				name: 'Juge, modèle : Claude Haiku 5.5, Principale',
			}),
		).toBeTruthy()

		await user.click(
			within(section).getByRole('button', { name: 'Enregistrer' }),
		)

		await waitFor(() => expect(puts(fetchMock)).toHaveLength(1))
		const [sent] = puts(fetchMock)
		expect(sent.judge).toEqual({
			provider: 'anthropic',
			model: 'claude-haiku-5-5',
		})
		expect(sent.embeddings).toEqual({
			provider: 'mistral',
			model: 'mistral-embed',
		})
		expect(sent.writer).toEqual({
			provider: 'anthropic',
			model: 'claude-haiku-5-5',
		})
	})

	it('keeps a saved choice and marks nothing as suggested', async () => {
		await open({
			'GET /api/v1/providers': ORG,
			'GET /api/v1/models': CATALOG,
			'GET /api/v1/model-assignments': {
				assignments: {
					extractor: { provider: 'anthropic', model: 'claude-sonnet-5-5' },
					judge: { provider: 'anthropic', model: 'claude-sonnet-5-5' },
					writer: { provider: 'anthropic', model: 'claude-sonnet-5-5' },
					embeddings: { provider: 'openai_compatible', model: 'bge-m3' },
					router: { provider: 'anthropic', model: 'claude-sonnet-5-5' },
				},
			},
		})
		const section = await screen.findByRole('region', {
			name: 'Étapes',
		})
		const judge = (await within(section).findByText('Juge')).closest(
			'li',
		) as HTMLElement
		expect(within(judge).queryByText('Suggéré')).toBeNull()
	})
})

describe('a Claude Code token', () => {
	const saved = { provider: 'anthropic', model: 'claude-sonnet-5-5' } as const
	const ASSIGNED = {
		assignments: {
			captain: saved,
			extractor: saved,
			judge: { provider: 'mistral', model: 'mistral-small' },
			writer: { provider: 'mistral', model: 'mistral-small' },
			embeddings: { provider: 'mistral', model: 'mistral-embed' },
			executor: 'claude-sonnet-5-5',
		},
	} satisfies Schemas.ModelAssignmentsResponse
	const token = keyResponse('anthropic', {
		id: 'token',
		label: 'Perso',
		auth: 'subscription',
	})
	const openWith = (keys: Schemas.KeyResponse[]) =>
		open({
			'GET /api/v1/providers': {
				providers: [
					{ kind: 'anthropic', strategy: 'priority', keys },
					{
						kind: 'mistral',
						strategy: 'priority',
						keys: [keyResponse('mistral')],
					},
				],
			},
			'GET /api/v1/harnesses': HARNESS_LIST,
			'GET /api/v1/models': {
				...WITH_EMBEDDINGS,
				models: [
					...WITH_EMBEDDINGS.models,
					{
						id: 'mistral-small',
						provider: 'mistral',
						key_ids: ['key-mistral'],
						display_name: 'Mistral Small',
						capabilities,
					},
				],
			},
			'GET /api/v1/model-assignments': ASSIGNED,
		})
	const step = async (label: string) =>
		(await screen.findByText(label, { selector: 'li span' })).closest(
			'li',
		) as HTMLElement

	it('names the steps it cannot serve and leaves its models out of them', async () => {
		const user = userEvent.setup()
		await openWith([token])

		expect(
			await screen.findByText(
				/2 étapes ne marcheront pas : Capitaine, Extracteur\./,
			),
		).toBeTruthy()
		const captain = await step('Capitaine')
		expect(within(captain).getByText(/ne marche pas ici/)).toBeTruthy()
		expect(
			within(await step('Exécutant')).queryByText(/ne marche pas ici/),
		).toBeNull()

		await user.click(
			within(captain).getByRole('button', {
				name: 'Capitaine, modèle : Claude Sonnet 5.5',
			}),
		)
		expect(
			(await screen.findAllByRole('option')).map(
				(option) => option.textContent,
			),
		).toEqual(['Mistral Small'])
	})

	it('steps aside for an API key of the same provider', async () => {
		await openWith([
			token,
			keyResponse('anthropic', { id: 'api', label: 'Clé équipe' }),
		])

		expect(
			await within(await step('Capitaine')).findByRole('button', {
				name: 'Capitaine, modèle : Claude Sonnet 5.5, Clé équipe',
			}),
		).toBeTruthy()
		expect(screen.queryByText(/ne marche pas ici/)).toBeNull()
		expect(screen.queryByText(/ne marcheront pas/)).toBeNull()
	})

	it('is never suggested to a fresh organization', async () => {
		await open({
			'GET /api/v1/providers': {
				providers: [{ kind: 'anthropic', strategy: 'priority', keys: [token] }],
			},
			'GET /api/v1/models': CATALOG,
			'GET /api/v1/model-assignments': { assignments: null },
		})
		expect(await step('Juge')).toBeTruthy()
		await screen.findAllByText('Perso')
		expect(screen.queryByText('Suggéré')).toBeNull()
	})
})

describe('two accounts of the same provider', () => {
	const PERSO = keyResponse('anthropic', {
		id: 'o1',
		label: 'Claude api perso',
	})
	const OSS = keyResponse('anthropic', { id: 'o2', label: 'Claude api OSS' })
	const haiku = { provider: 'anthropic', model: 'claude-haiku-5-5' } as const
	const assigned = (
		captain: Schemas.ModelRefDto,
	): Schemas.ModelAssignmentsResponse => ({
		assignments: {
			captain,
			extractor: haiku,
			judge: haiku,
			writer: haiku,
			embeddings: { provider: 'openai_compatible', model: 'bge-m3' },
		},
	})
	const openWith = (
		captain: Schemas.ModelRefDto,
		{
			keys = [PERSO, OSS],
			silent = [],
		}: { keys?: Schemas.KeyResponse[]; silent?: string[] } = {},
	) =>
		open({
			'GET /api/v1/providers': {
				providers: [{ kind: 'anthropic', strategy: 'priority', keys }],
			},
			'GET /api/v1/models': {
				errors: silent.map((key_id) => ({
					provider: 'anthropic',
					key_id,
					message: 'unauthorized',
				})),
				models: CATALOG.models.map((model) => ({
					...model,
					key_ids: ['o1', 'o2'].filter((id) => !silent.includes(id)),
				})),
			},
			'GET /api/v1/model-assignments': assigned(captain),
			'PUT /api/v1/model-assignments': assigned(captain),
		})
	const captainStep = async () =>
		(await screen.findByText('Capitaine')).closest('li') as HTMLElement
	const openCaptain = async (user: ReturnType<typeof userEvent.setup>) =>
		user.click(
			await screen.findByRole('button', { name: /^Capitaine, modèle :/ }),
		)
	const accounts = () =>
		within(screen.getByRole('group', { name: 'Fournisseurs' }))
			.getAllByRole('button')
			.map((button) => button.getAttribute('aria-label'))

	it('shows one entry per account and saves the one picked', async () => {
		const user = userEvent.setup()
		const fetchMock = await openWith(haiku)
		expect(
			await within(await captainStep()).findByText(
				/Compte non choisi : Matos choisit parmi 2/,
			),
		).toBeTruthy()

		await openCaptain(user)
		expect(accounts()).toEqual([
			'Claude api perso · Anthropic API (organisation)',
			'Claude api OSS · Anthropic API (organisation)',
		])
		await user.click(screen.getByRole('button', { name: /^Claude api OSS/ }))
		await user.click(screen.getByRole('option', { name: 'Claude Sonnet 5.5' }))

		expect(
			await screen.findByRole('button', {
				name: 'Capitaine, modèle : Claude Sonnet 5.5, Claude api OSS',
			}),
		).toBeTruthy()
		expect(
			within(await captainStep()).queryByText(/Compte non choisi/),
		).toBeNull()
		await user.click(screen.getByRole('button', { name: 'Enregistrer' }))
		await waitFor(() => expect(puts(fetchMock)).toHaveLength(1))
		const [sent] = puts(fetchMock)
		expect(sent.captain).toEqual({
			provider: 'anthropic',
			model: 'claude-sonnet-5-5',
			key_id: 'o2',
		})
		expect(sent.writer).toEqual(haiku)
	})

	it('keeps an account that does not answer in the list and says so', async () => {
		const user = userEvent.setup()
		await openWith(haiku, { silent: ['o2'] })
		await openCaptain(user)
		await waitFor(() => expect(accounts()).toHaveLength(2))
		await user.click(screen.getByRole('button', { name: /^Claude api OSS/ }))
		expect(screen.getByText(/Ce compte ne répond pas/)).toBeTruthy()
		expect(within(screen.getByRole('listbox')).queryByRole('option')).toBeNull()
	})

	it('warns when the chosen account is gone', async () => {
		await openWith({ ...haiku, key_id: 'deleted' })
		expect(
			await screen.findByRole('button', {
				name: 'Capitaine, modèle : Claude Haiku 5.5, Compte indisponible',
			}),
		).toBeTruthy()
		expect(
			within(await captainStep()).getByText(
				/Compte indisponible : choisis-en un autre/,
			),
		).toBeTruthy()
	})
})
