import { screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, describe, expect, it, vi } from 'vitest'
import type { Schemas } from '#/api/api.client'
import { renderAtPath } from '#/components/layout/test-router'
import { ProvidersPage } from '#/domain/providers/feature/providers-page'
import { clearAuth } from '#/store/auth.store'
import { mockApi, withQueryClient } from '#/test-utils/api-mock'
import { keyResponse } from '#/test-utils/harnesses'

const SECRET = 'sk-ant-api03-super-secret'
const TOKEN = 'sk-ant-oat01-super-secret'
const NO_CONTENT = { status: 204, body: undefined }

function group(
	kind: Schemas.ProviderKindDto,
	keys: Schemas.KeyResponse[],
): Schemas.UserProviderGroupResponse {
	return {
		kind,
		strategy: 'priority',
		keys,
		default_model: null,
		is_default: false,
	}
}

const ANTHROPIC = group('anthropic', [
	keyResponse('anthropic', { id: 'k1', label: 'Perso', auth: 'subscription' }),
	keyResponse('anthropic', {
		id: 'k2',
		label: 'Secours',
		preview: 'wxyz',
		priority: 5,
		cooldown_until: '2999-01-01T00:00:00Z',
	}),
])
const MISTRAL = group('mistral', [
	keyResponse('mistral', { id: 'k3', label: 'Mistral perso' }),
])
const LISTED = {
	'GET /api/v1/me/providers': { providers: [ANTHROPIC, MISTRAL] },
}

async function open(routes: Parameters<typeof mockApi>[0]) {
	const fetchMock = mockApi(routes)
	await renderAtPath(withQueryClient(<ProvidersPage />), '/providers')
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

async function act(
	user: ReturnType<typeof userEvent.setup>,
	name: string,
	action: string,
) {
	await user.click(
		await screen.findByRole('button', { name: `Actions pour ${name}` }),
	)
	await user.click(await screen.findByRole('menuitem', { name: action }))
}

async function startAdding(user: ReturnType<typeof userEvent.setup>) {
	await user.click(
		await screen.findByRole('button', { name: 'Ajouter un fournisseur' }),
	)
	return screen.findByRole('dialog')
}

afterEach(() => {
	vi.unstubAllGlobals()
	clearAuth()
})

describe('ProvidersPage', () => {
	it('lists each provider with its name, type and state', async () => {
		await open(LISTED)
		const perso = await screen.findByRole('listitem', { name: 'Perso' })
		expect(within(perso).getByText('Claude Code')).toBeTruthy()
		expect(within(perso).getByText('Personnel')).toBeTruthy()
		expect(within(perso).getByText('jeton ••••abcd')).toBeTruthy()
		expect(within(perso).getByText('Jamais utilisé')).toBeTruthy()
		expect(perso.querySelector('[data-logo="claude_code"]')).toBeTruthy()
		const spare = screen.getByRole('listitem', { name: 'Secours' })
		expect(within(spare).getByText('Anthropic API')).toBeTruthy()
		expect(within(spare).getByText(/En pause jusqu'à/)).toBeTruthy()
		expect(screen.getByRole('listitem', { name: 'Mistral perso' })).toBeTruthy()
		expect(screen.queryByText('OpenAI')).toBeNull()
	})

	it('explains the empty state', async () => {
		await open({ 'GET /api/v1/me/providers': { providers: [] } })
		expect(await screen.findByText('Aucun fournisseur')).toBeTruthy()
		expect(
			screen.getAllByRole('button', { name: 'Ajouter un fournisseur' }),
		).toHaveLength(1)
	})

	it('shows a load error', async () => {
		await open({
			'GET /api/v1/me/providers': {
				status: 500,
				body: { code: 'boom', message: 'boom', status: 500 },
			},
		})
		expect(
			await screen.findByText('Impossible de charger les fournisseurs.'),
		).toBeTruthy()
	})

	it('adds a Claude Code provider from its setup token', async () => {
		const user = userEvent.setup()
		const fetchMock = await open({
			'GET /api/v1/me/providers': { providers: [] },
			'POST /api/v1/me/providers/anthropic/keys': {
				status: 201,
				body: keyResponse('anthropic'),
			},
		})
		const dialog = await startAdding(user)
		expect(
			within(within(dialog).getByRole('radiogroup', { name: 'Type' }))
				.getAllByRole('radio')
				.map((radio) => (radio as HTMLInputElement).value),
		).toEqual([
			'anthropic',
			'claude_code',
			'openai',
			'mistral',
			'google',
			'openai_compatible',
		])
		expect(
			within(dialog).queryByRole('radiogroup', { name: 'Portée' }),
		).toBeNull()
		await user.click(within(dialog).getByRole('radio', { name: 'Claude Code' }))
		await user.type(within(dialog).getByLabelText('Nom'), 'Perso')
		const secret = within(dialog).getByLabelText(
			'Jeton Claude Code',
		) as HTMLInputElement
		expect(secret.type).toBe('password')
		await user.type(secret, SECRET)
		await user.click(
			within(dialog).getByRole('button', { name: 'Enregistrer' }),
		)
		expect(
			await within(dialog).findByText(/pas un jeton Claude Code/),
		).toBeTruthy()
		expect(calls(fetchMock, 'POST')).toHaveLength(0)
		await user.clear(secret)
		await user.type(secret, TOKEN)
		await user.click(
			within(dialog).getByRole('button', { name: 'Enregistrer' }),
		)
		expect(await screen.findByText('Fournisseur ajouté')).toBeTruthy()
		expect(calls(fetchMock, 'POST')).toEqual([
			{
				path: '/api/v1/me/providers/anthropic/keys',
				body: { label: 'Perso', api_key: TOKEN },
			},
		])
		expect(document.body.innerHTML).not.toContain(TOKEN)
	})

	it('adds a compatible server with its URL and no key', async () => {
		const user = userEvent.setup()
		const fetchMock = await open({
			...LISTED,
			'POST /api/v1/me/providers/openai_compatible/keys': {
				status: 201,
				body: keyResponse('openai_compatible'),
			},
		})
		const dialog = await startAdding(user)
		await user.click(
			within(dialog).getByRole('radio', { name: 'Compatible OpenAI' }),
		)
		await user.type(within(dialog).getByLabelText('Nom'), 'Ollama')
		await user.type(
			within(dialog).getByLabelText('URL de base'),
			'http://ollama:11434/v1',
		)
		await user.click(
			within(dialog).getByRole('button', { name: 'Enregistrer' }),
		)
		expect(await screen.findByText('Fournisseur ajouté')).toBeTruthy()
		expect(calls(fetchMock, 'POST')[0]?.body).toEqual({
			label: 'Ollama',
			base_url: 'http://ollama:11434/v1',
		})
	})

	it('keeps the form open when the save is refused', async () => {
		const user = userEvent.setup()
		await open({
			...LISTED,
			'POST /api/v1/me/providers/anthropic/keys': {
				status: 422,
				body: { code: 'invalid', message: 'bad', status: 422 },
			},
		})
		const dialog = await startAdding(user)
		await user.type(within(dialog).getByLabelText('Nom'), 'Autre')
		await user.type(within(dialog).getByLabelText('Clé API'), SECRET)
		await user.click(
			within(dialog).getByRole('button', { name: 'Enregistrer' }),
		)
		expect(await within(dialog).findByText(/Paramètres refusés/)).toBeTruthy()
	})

	it('turns a provider off', async () => {
		const user = userEvent.setup()
		const fetchMock = await open({
			...LISTED,
			'PATCH /api/v1/me/providers/keys/k1': keyResponse('anthropic'),
		})
		await user.click(
			await screen.findByRole('switch', { name: 'Activer Perso' }),
		)
		expect(await screen.findByText('Fournisseur désactivé')).toBeTruthy()
		expect(calls(fetchMock, 'PATCH')).toEqual([
			{ path: '/api/v1/me/providers/keys/k1', body: { enabled: false } },
		])
	})

	it('renames a provider, and orders it when another has its type', async () => {
		const user = userEvent.setup()
		const fetchMock = await open({
			...LISTED,
			'PATCH /api/v1/me/providers/keys/k2': keyResponse('anthropic'),
		})
		await act(user, 'Mistral perso', 'Modifier')
		expect(screen.queryByLabelText(/Priorité/)).toBeNull()
		await user.click(screen.getByRole('button', { name: 'Annuler' }))
		await act(user, 'Secours', 'Modifier')
		expect(screen.queryByLabelText('Clé API')).toBeNull()
		const priority = screen.getByLabelText(/Priorité/)
		await user.clear(priority)
		await user.type(priority, '101')
		await user.click(screen.getByRole('button', { name: 'Enregistrer' }))
		expect(await screen.findByText(/entre 0 et 100/)).toBeTruthy()
		await user.clear(priority)
		await user.type(priority, '9')
		await user.click(screen.getByRole('button', { name: 'Enregistrer' }))
		expect(await screen.findByText('Fournisseur modifié')).toBeTruthy()
		expect(calls(fetchMock, 'PATCH')).toEqual([
			{
				path: '/api/v1/me/providers/keys/k2',
				body: { label: 'Secours', priority: 9 },
			},
		])
	})

	it('shows the order only for types with several providers', async () => {
		const user = userEvent.setup()
		const fetchMock = await open({
			...LISTED,
			'PUT /api/v1/me/providers/anthropic/routing': NO_CONTENT,
		})
		await user.click(await screen.findByText('Réglages avancés'))
		expect(screen.queryByLabelText('Stratégie Mistral · personnel')).toBeNull()
		await user.selectOptions(
			screen.getByLabelText('Stratégie Anthropic · personnel'),
			'round_robin',
		)
		expect(await screen.findByText('Ordre enregistré')).toBeTruthy()
		expect(calls(fetchMock, 'PUT')[0]?.body).toEqual({
			strategy: 'round_robin',
		})
	})

	it('tests a provider and shows the verdict', async () => {
		const user = userEvent.setup()
		await open({
			...LISTED,
			'POST /api/v1/me/providers/keys/k1/test': {
				ok: false,
				error: 'clé rejetée',
				models: [],
			},
		})
		await act(user, 'Perso', 'Tester la connexion')
		expect(await screen.findByText('clé rejetée')).toBeTruthy()
	})

	it('deletes a provider after confirmation', async () => {
		const user = userEvent.setup()
		const fetchMock = await open({
			...LISTED,
			'DELETE /api/v1/me/providers/keys/k2': NO_CONTENT,
		})
		await act(user, 'Secours', 'Supprimer')
		const alert = await screen.findByRole('alertdialog')
		expect(within(alert).getByText(/leurs tâches seront refusées/)).toBeTruthy()
		expect(calls(fetchMock, 'DELETE')).toHaveLength(0)
		await user.click(within(alert).getByRole('button', { name: 'Supprimer' }))
		expect(await screen.findByText('Fournisseur supprimé')).toBeTruthy()
		expect(calls(fetchMock, 'DELETE')).toHaveLength(1)
	})
})
