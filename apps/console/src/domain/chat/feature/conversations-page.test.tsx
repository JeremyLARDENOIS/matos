import { fireEvent, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { api } from '#/api'
import { renderAtPath } from '#/components/layout/test-router'
import { ConversationsPage } from '#/domain/chat/feature/conversations-page'
import { createTestClient, json } from '#/domain/chat/test-utils'
import { clearAuth, setAuth } from '#/store/auth.store'

const NOW = '2026-12-01T10:00:00Z'

const conversation = (id: string, title: string, archived = false) => ({
	id,
	title,
	model: null,
	repositories: [],
	input_tokens: 0,
	output_tokens: 0,
	cost_micros: 1_500_000,
	full: false,
	archived,
	created_at: NOW,
	updated_at: NOW,
})

const GITHUB = {
	installation: { account_login: 'acme' },
	app: null,
}
const REPOSITORIES = {
	repositories: ['web', 'api'].map((name) => ({
		full_name: `acme/${name}`,
		html_url: '',
		name,
		owner: 'acme',
		private: false,
	})),
}

describe('ConversationsPage', () => {
	const fetchMock = vi.fn()
	let harness: ReturnType<typeof createTestClient>

	beforeEach(() => {
		harness = createTestClient()
		api.setBaseUrl('http://api.test')
		vi.stubGlobal('fetch', fetchMock)
		setAuth({ accessToken: 'tok', isAuthenticated: true })
	})

	afterEach(() => {
		fetchMock.mockReset()
		vi.unstubAllGlobals()
		clearAuth()
		harness.client.clear()
	})

	function render() {
		return renderAtPath(
			<harness.Provider>
				<ConversationsPage />
			</harness.Provider>,
			'/chat',
			['/chat/$conversationId'],
		)
	}

	function bodyOf(method: string, path: string): unknown {
		const call = fetchMock.mock.calls.find(
			([url, init]) =>
				new URL(String(url)).pathname === path &&
				(init as RequestInit | undefined)?.method === method,
		)
		return call ? JSON.parse(String((call[1] as RequestInit).body)) : undefined
	}

	it('lists the conversations with title, age and cost', async () => {
		fetchMock.mockImplementation(async () =>
			json(200, {
				conversations: [
					conversation('c1', 'Ajoute un README'),
					conversation('c2', 'Ancienne', true),
				],
			}),
		)
		await render()

		const link = await screen.findByRole('link', { name: 'Ajoute un README' })
		expect(link.getAttribute('href')).toBe('/chat/c1')
		expect(screen.queryByText('Ancienne')).toBeNull()
		expect(screen.getByText(/1,50/)).toBeTruthy()
	})

	it('archives a conversation', async () => {
		fetchMock.mockImplementation(async (_url: string, init?: RequestInit) =>
			init?.method === 'PATCH'
				? json(200, conversation('c1', 'Ajoute un README', true))
				: json(200, {
						conversations: [conversation('c1', 'Ajoute un README')],
					}),
		)
		await render()
		const user = userEvent.setup()

		await user.click(
			await screen.findByRole('button', { name: 'Archiver Ajoute un README' }),
		)

		await waitFor(() =>
			expect(bodyOf('PATCH', '/api/v1/conversations/c1')).toEqual({
				archived: true,
			}),
		)
	})

	it('posts the first message of a new conversation', async () => {
		fetchMock.mockImplementation(async (_url: string, init?: RequestInit) =>
			init?.method === 'POST'
				? json(201, { id: 'c9' })
				: json(200, { conversations: [] }),
		)
		await render()
		const user = userEvent.setup()

		await user.type(
			await screen.findByLabelText('Message au Capitaine'),
			'Ajoute un README',
		)
		await user.click(
			screen.getByRole('button', { name: 'Nouvelle conversation' }),
		)

		await waitFor(() =>
			expect(bodyOf('POST', '/api/v1/conversations')).toEqual({
				message: 'Ajoute un README',
			}),
		)
	})

	it('opens the conversation on the repositories picked in the plus menu', async () => {
		fetchMock.mockImplementation(async (url: string, init?: RequestInit) => {
			const path = new URL(String(url)).pathname
			if (init?.method === 'POST') return json(201, { id: 'c9' })
			if (path === '/api/v1/integrations/github') return json(200, GITHUB)
			if (path === '/api/v1/integrations/github/repositories')
				return json(200, REPOSITORIES)
			return json(200, { conversations: [] })
		})
		await render()
		const user = userEvent.setup()

		await user.type(
			await screen.findByLabelText('Message au Capitaine'),
			'Ajoute un README',
		)
		await user.click(
			screen.getByRole('button', { name: 'Ajouter un fichier ou des dépôts' }),
		)
		expect(screen.queryByRole('menuitem', { name: /Projet/ })).toBeNull()
		await user.click(await screen.findByRole('menuitem', { name: /Dépôts/ }))
		fireEvent.click(
			await screen.findByRole('menuitemcheckbox', { name: 'acme/web' }),
		)
		await user.keyboard('{Escape}')
		await user.click(
			await screen.findByRole('button', { name: 'Nouvelle conversation' }),
		)

		await waitFor(() =>
			expect(bodyOf('POST', '/api/v1/conversations')).toEqual({
				message: 'Ajoute un README',
				repositories: ['acme/web'],
			}),
		)
	})
})
