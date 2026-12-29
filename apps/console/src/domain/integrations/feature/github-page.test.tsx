import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { renderAtPath } from '#/components/layout/test-router'
import { GithubPage } from '#/domain/integrations/feature/github-page'
import { clearAuth } from '#/store/auth.store'
import { mockApi, withQueryClient } from '#/test-utils/api-mock'
import { teamAgent } from '#/test-utils/team-agents'

const APP = {
	slug: 'matos-acme-1a2b3c',
	owner_login: 'acme',
	owner_type: 'Organization',
	html_url: 'https://github.com/apps/matos-acme-1a2b3c',
	created_by: 'u',
	created_at: '2026-11-01T00:00:00Z',
}
const INSTALLATION = {
	account_login: 'acme',
	installation_id: 7,
	connected_by: 'alice',
	connected_at: '2026-11-02T00:00:00Z',
}

async function open(routes: Parameters<typeof mockApi>[0], banner?: string) {
	const fetchMock = mockApi(routes)
	await renderAtPath(
		withQueryClient(<GithubPage banner={banner} />),
		'/settings/integrations/github',
		['/agents/$agentId/{-$tab}'],
	)
	return fetchMock
}

function calls(fetchMock: ReturnType<typeof mockApi>, method: string) {
	return fetchMock.mock.calls
		.filter(([, init]) => (init?.method ?? 'GET') === method)
		.map(([url, init]) => ({
			path: new URL(String(url)).pathname,
			body: init?.body ? JSON.parse(String(init.body)) : undefined,
		}))
}

afterEach(() => {
	vi.restoreAllMocks()
	vi.unstubAllGlobals()
	clearAuth()
	for (const form of document.querySelectorAll('form[action]')) form.remove()
})

describe('GitHub settings page', () => {
	it('creates the app through the manifest flow for an organization', async () => {
		const user = userEvent.setup()
		const submit = vi
			.spyOn(HTMLFormElement.prototype, 'submit')
			.mockImplementation(() => {})
		const fetchMock = await open({
			'GET /api/v1/integrations/github': { app: null, installation: null },
			'POST /api/v1/integrations/github/app/manifest': {
				action_url:
					'https://github.com/organizations/acme/settings/apps/new?state=s1',
				manifest: '{"name":"Matos Acme"}',
				state: 's1',
			},
		})

		expect(
			await screen.findByText(/Étape 1 · Créer l'application GitHub/),
		).toBeTruthy()
		expect(screen.getByText('Non configurée')).toBeTruthy()
		expect(
			(
				screen.getByRole('button', {
					name: 'Installer sur GitHub',
				}) as HTMLButtonElement
			).disabled,
		).toBe(true)

		await user.type(
			screen.getByRole('textbox', { name: /Login de l'organisation/ }),
			'acme',
		)
		await user.click(
			screen.getByRole('button', { name: "Créer l'application GitHub" }),
		)

		await waitFor(() => expect(submit).toHaveBeenCalledTimes(1))
		expect(calls(fetchMock, 'POST')).toEqual([
			{
				path: '/api/v1/integrations/github/app/manifest',
				body: { owner: { type: 'organization', login: 'acme' } },
			},
		])
		const form = submit.mock.contexts[0] as HTMLFormElement
		expect(form.getAttribute('action')).toBe(
			'https://github.com/organizations/acme/settings/apps/new?state=s1',
		)
		expect(form.method).toBe('post')
		expect(
			(form.querySelector('input[name="manifest"]') as HTMLInputElement).value,
		).toBe('{"name":"Matos Acme"}')
	})

	it('asks for a valid organization login before calling the API', async () => {
		const user = userEvent.setup()
		const fetchMock = await open({
			'GET /api/v1/integrations/github': { app: null, installation: null },
		})

		await user.click(
			await screen.findByRole('button', {
				name: "Créer l'application GitHub",
			}),
		)

		expect(
			await screen.findByText(/Indique le login de l'organisation GitHub/),
		).toBeTruthy()
		expect(calls(fetchMock, 'POST')).toEqual([])
	})

	it('creates the app on a personal account without a login', async () => {
		const user = userEvent.setup()
		vi.spyOn(HTMLFormElement.prototype, 'submit').mockImplementation(() => {})
		const fetchMock = await open({
			'GET /api/v1/integrations/github': { app: null, installation: null },
			'POST /api/v1/integrations/github/app/manifest': {
				action_url: 'https://github.com/settings/apps/new?state=s1',
				manifest: '{}',
				state: 's1',
			},
		})

		await user.click(
			await screen.findByRole('radio', { name: 'Mon compte GitHub personnel' }),
		)
		await user.click(
			screen.getByRole('button', { name: "Créer l'application GitHub" }),
		)

		await waitFor(() =>
			expect(calls(fetchMock, 'POST')[0]?.body).toEqual({
				owner: { type: 'user' },
			}),
		)
	})

	it('explains a refusal to a member who is not an admin', async () => {
		const user = userEvent.setup()
		await open({
			'GET /api/v1/integrations/github': { app: null, installation: null },
			'POST /api/v1/integrations/github/app/manifest': {
				status: 403,
				body: { code: 'forbidden', message: 'forbidden', status: 403 },
			},
		})

		await user.type(
			await screen.findByRole('textbox', { name: /Login de l'organisation/ }),
			'acme',
		)
		await user.click(
			screen.getByRole('button', { name: "Créer l'application GitHub" }),
		)

		expect(
			await screen.findByText(
				"Seul un administrateur de l'organisation peut configurer GitHub.",
			),
		).toBeTruthy()
	})

	it('sends the admin to the installation page once the app exists', async () => {
		const user = userEvent.setup()
		const assign = vi.fn()
		vi.stubGlobal('location', { ...window.location, assign })
		await open(
			{
				'GET /api/v1/integrations/github': { app: APP, installation: null },
				'GET /api/v1/integrations/github/install': {
					url: 'https://github.com/apps/matos-acme-1a2b3c/installations/new?state=s2',
				},
			},
			'Application GitHub créée. Installe-la maintenant sur GitHub.',
		)

		expect(
			await screen.findByText(
				'Application GitHub créée. Installe-la maintenant sur GitHub.',
			),
		).toBeTruthy()
		expect(await screen.findByText(APP.slug)).toBeTruthy()
		expect(screen.getByText('À installer')).toBeTruthy()
		expect(screen.queryByRole('heading', { name: 'Dépôts' })).toBeNull()
		await user.click(
			screen.getByRole('button', { name: 'Installer sur GitHub' }),
		)

		await waitFor(() =>
			expect(assign).toHaveBeenCalledWith(
				'https://github.com/apps/matos-acme-1a2b3c/installations/new?state=s2',
			),
		)
	})

	it('shows the installed app, the access of each agent, and disconnects', async () => {
		const user = userEvent.setup()
		const fetchMock = await open({
			'GET /api/v1/integrations/github': {
				app: APP,
				installation: INSTALLATION,
			},
			'GET /api/v1/integrations/github/repositories': {
				repositories: [
					{
						owner: 'acme',
						name: 'web',
						full_name: 'acme/web',
						private: true,
						html_url: 'https://github.com/acme/web',
					},
					{
						owner: 'acme',
						name: 'api',
						full_name: 'acme/api',
						private: false,
						html_url: 'https://github.com/acme/api',
					},
				],
			},
			'GET /api/v1/team/agents': {
				items: [
					teamAgent('a-dev', 'Exécutant', {
						repository_grants: ['Acme/Web'],
					}),
					teamAgent('a-old', 'Ancien', { archived: true }),
				],
			},
			'GET /api/v1/projects': {
				items: [
					{
						project: {
							id: 'p1',
							name: 'Site',
							repository: 'acme/web',
							aliases: [],
							archived: false,
							description: '',
							created_by: 'u',
							created_at: '2026-11-01T00:00:00Z',
							updated_at: '2026-11-01T00:00:00Z',
						},
					},
				],
			},
			'DELETE /api/v1/integrations/github': { app: APP, installation: null },
		})

		expect(await screen.findByText('Installée sur acme')).toBeTruthy()
		expect(screen.getByText('Active')).toBeTruthy()
		expect(screen.getByText(/connectée par alice/)).toBeTruthy()
		expect(
			screen
				.getByRole('link', { name: /Gérer sur GitHub/ })
				.getAttribute('href'),
		).toBe(APP.html_url)
		const section = (
			await screen.findByRole('heading', { name: 'Dépôts' })
		).closest('section') as HTMLElement
		expect(within(section).getByText('2 dépôts visibles')).toBeTruthy()
		expect(
			await within(section).findByRole('link', { name: /Exécutant/ }),
		).toBeTruthy()
		expect(within(section).queryByText('Ancien')).toBeNull()
		const web = within(section)
			.getByRole('rowheader', { name: /acme\/web/ })
			.closest('tr') as HTMLElement
		expect(within(web).getByText('Autorisé')).toBeTruthy()
		expect(await within(web).findByText('Site')).toBeTruthy()
		const api = within(section)
			.getByRole('rowheader', { name: /acme\/api/ })
			.closest('tr') as HTMLElement
		expect(within(api).getByText('Aucun')).toBeTruthy()

		await user.click(screen.getByRole('button', { name: 'Déconnecter' }))
		const dialog = await screen.findByRole('alertdialog')
		await user.click(
			within(dialog).getByRole('button', { name: 'Déconnecter' }),
		)

		await waitFor(() =>
			expect(calls(fetchMock, 'DELETE')).toEqual([
				{ path: '/api/v1/integrations/github', body: undefined },
			]),
		)
		expect(await screen.findByText('GitHub déconnecté')).toBeTruthy()
	})

	it('says when the app reaches no repository', async () => {
		await open({
			'GET /api/v1/integrations/github': {
				app: APP,
				installation: INSTALLATION,
			},
			'GET /api/v1/integrations/github/repositories': { repositories: [] },
			'GET /api/v1/team/agents': { items: [] },
		})
		expect(await screen.findByText(/n'a accès à aucun dépôt/)).toBeTruthy()
	})

	it('shows a load error for the repositories', async () => {
		await open({
			'GET /api/v1/integrations/github': {
				app: APP,
				installation: INSTALLATION,
			},
			'GET /api/v1/integrations/github/repositories': {
				status: 500,
				body: { code: 'boom', message: 'boom', status: 500 },
			},
			'GET /api/v1/team/agents': { items: [] },
		})
		expect(
			await screen.findByText('Impossible de charger les dépôts GitHub.'),
		).toBeTruthy()
	})

	describe('personal account', () => {
		const ORG = { app: null, installation: null }

		it('shows the connected login and disconnects after confirmation', async () => {
			const user = userEvent.setup()
			const fetchMock = await open({
				'GET /api/v1/integrations/github': ORG,
				'GET /api/v1/me/github': {
					connected: true,
					login: 'octo',
					connected_at: '2026-11-03T00:00:00Z',
				},
				'DELETE /api/v1/me/github': { status: 204, body: null },
			})

			expect(await screen.findByText('@octo')).toBeTruthy()
			expect(screen.getByText('Liée')).toBeTruthy()
			await user.click(screen.getByRole('button', { name: 'Déconnecter' }))
			const dialog = await screen.findByRole('alertdialog')
			await user.click(
				within(dialog).getByRole('button', { name: 'Déconnecter' }),
			)

			await waitFor(() =>
				expect(calls(fetchMock, 'DELETE')).toEqual([
					{ path: '/api/v1/me/github', body: undefined },
				]),
			)
		})

		it('fetches the authorize url and sends the browser there', async () => {
			const user = userEvent.setup()
			const assign = vi.fn()
			vi.stubGlobal('location', { ...window.location, assign })
			await open({
				'GET /api/v1/integrations/github': ORG,
				'GET /api/v1/me/github': { connected: false },
				'GET /api/v1/me/github/authorize': {
					url: 'https://github.com/login/oauth/authorize?client_id=x',
				},
			})

			expect(await screen.findByText(/seront faits en ton nom/)).toBeTruthy()
			await user.click(
				screen.getByRole('button', { name: 'Connecter mon compte GitHub' }),
			)

			await waitFor(() =>
				expect(assign).toHaveBeenCalledWith(
					'https://github.com/login/oauth/authorize?client_id=x',
				),
			)
		})

		it('says an admin must create the app when the organization has none', async () => {
			const user = userEvent.setup()
			await open({
				'GET /api/v1/integrations/github': ORG,
				'GET /api/v1/me/github': { connected: false },
				'GET /api/v1/me/github/authorize': {
					status: 409,
					body: { code: 'github_app_missing', message: 'x', status: 409 },
				},
			})

			await user.click(
				await screen.findByRole('button', {
					name: 'Connecter mon compte GitHub',
				}),
			)

			expect(
				await screen.findByText(
					"L'organisation n'a pas encore d'application GitHub : un admin doit la créer.",
				),
			).toBeTruthy()
		})

		it('stays visible when the organization integration cannot be read', async () => {
			await open({
				'GET /api/v1/integrations/github': {
					status: 403,
					body: { code: 'forbidden', message: 'x', status: 403 },
				},
				'GET /api/v1/me/github': { connected: false },
			})

			expect(
				await screen.findByRole('button', {
					name: 'Connecter mon compte GitHub',
				}),
			).toBeTruthy()
		})
	})

	describe('personal token', () => {
		const ORG = { app: null, installation: null }
		const SECRET = 'github_pat_SECRET123456'
		const CONNECTED = {
			connected: true,
			login: 'octo',
			connected_at: '2026-11-03T00:00:00Z',
		}
		const TOKEN = {
			login: 'octo',
			preview: 'f3a9',
			expires_at: '2099-01-01T00:00:00Z',
			active: true,
		}

		it('offers a password input when there is no token', async () => {
			await open({
				'GET /api/v1/integrations/github': ORG,
				'GET /api/v1/me/github': { ...CONNECTED, personal_token: null },
			})

			expect(
				await screen.findByText('Jeton personnel (optionnel)'),
			).toBeTruthy()
			const input = screen.getByLabelText('Jeton GitHub') as HTMLInputElement
			expect(input.type).toBe('password')
			expect(screen.getByRole('button', { name: 'Enregistrer' })).toBeTruthy()
			const link = screen.getByRole('link', { name: /Créer un jeton/ })
			expect(link.getAttribute('href')).toBe(
				'https://github.com/settings/personal-access-tokens/new',
			)
			expect(link.getAttribute('target')).toBe('_blank')
		})

		it('saves the token, clears the input and never renders it back', async () => {
			const user = userEvent.setup()
			const fetchMock = mockApi({
				'GET /api/v1/integrations/github': ORG,
				'GET /api/v1/me/github': { ...CONNECTED, personal_token: null },
				'PUT /api/v1/me/github/token': {
					...CONNECTED,
					personal_token: TOKEN,
				},
			})
			await renderAtPath(
				withQueryClient(<GithubPage />),
				'/settings/integrations/github',
			)

			const input = (await screen.findByLabelText(
				'Jeton GitHub',
			)) as HTMLInputElement
			await user.type(input, SECRET)
			expect(input.value).toBe(SECRET)
			await user.click(screen.getByRole('button', { name: 'Enregistrer' }))

			await waitFor(() =>
				expect(calls(fetchMock, 'PUT')).toEqual([
					{ path: '/api/v1/me/github/token', body: { token: SECRET } },
				]),
			)
			expect(input.value).toBe('')
			expect(document.body.innerHTML).not.toContain(SECRET)
		})

		it('says GitHub refused the token on a 400', async () => {
			const user = userEvent.setup()
			await open({
				'GET /api/v1/integrations/github': ORG,
				'GET /api/v1/me/github': { ...CONNECTED, personal_token: null },
				'PUT /api/v1/me/github/token': {
					status: 400,
					body: { code: 'github_token_refused', message: 'x', status: 400 },
				},
			})

			await user.type(await screen.findByLabelText('Jeton GitHub'), SECRET)
			await user.click(screen.getByRole('button', { name: 'Enregistrer' }))

			expect(await screen.findByText('GitHub a refusé ce jeton.')).toBeTruthy()
		})

		it('shows the saved token and its priority line without the secret', async () => {
			await open({
				'GET /api/v1/integrations/github': ORG,
				'GET /api/v1/me/github': { ...CONNECTED, personal_token: TOKEN },
			})

			expect(await screen.findByText(/Jeton de/)).toBeTruthy()
			expect(screen.getByText('(…f3a9)')).toBeTruthy()
			expect(screen.getByText(/expire le/)).toBeTruthy()
			expect(
				screen.getByText(
					"Utilisé à la place de l'autorisation via l'application.",
				),
			).toBeTruthy()
			expect(screen.queryByLabelText('Jeton GitHub')).toBeNull()
		})

		it('toggles the token off', async () => {
			const user = userEvent.setup()
			const fetchMock = await open({
				'GET /api/v1/integrations/github': ORG,
				'GET /api/v1/me/github': { ...CONNECTED, personal_token: TOKEN },
				'PATCH /api/v1/me/github/token': {
					...CONNECTED,
					personal_token: { ...TOKEN, active: false },
				},
			})

			await user.click(
				await screen.findByRole('switch', { name: 'Utiliser ce jeton' }),
			)

			await waitFor(() =>
				expect(calls(fetchMock, 'PATCH')).toEqual([
					{ path: '/api/v1/me/github/token', body: { active: false } },
				]),
			)
		})

		it('shows the input again on Remplacer', async () => {
			const user = userEvent.setup()
			await open({
				'GET /api/v1/integrations/github': ORG,
				'GET /api/v1/me/github': { ...CONNECTED, personal_token: TOKEN },
			})

			await user.click(await screen.findByRole('button', { name: 'Remplacer' }))

			expect(screen.getByLabelText('Jeton GitHub')).toBeTruthy()
		})

		it('deletes the token after confirmation', async () => {
			const user = userEvent.setup()
			const fetchMock = await open({
				'GET /api/v1/integrations/github': ORG,
				'GET /api/v1/me/github': { ...CONNECTED, personal_token: TOKEN },
				'DELETE /api/v1/me/github/token': { status: 204, body: null },
			})

			await user.click(await screen.findByRole('button', { name: 'Supprimer' }))
			const dialog = await screen.findByRole('alertdialog')
			await user.click(
				within(dialog).getByRole('button', { name: 'Supprimer' }),
			)

			await waitFor(() =>
				expect(calls(fetchMock, 'DELETE')).toEqual([
					{ path: '/api/v1/me/github/token', body: undefined },
				]),
			)
		})

		it('warns when the token has expired', async () => {
			await open({
				'GET /api/v1/integrations/github': ORG,
				'GET /api/v1/me/github': {
					...CONNECTED,
					personal_token: { ...TOKEN, expires_at: '2020-01-01T00:00:00Z' },
				},
			})

			expect(await screen.findByText(/expiré le/)).toBeTruthy()
			expect(screen.getByText(/Ce jeton a expiré/)).toBeTruthy()
		})
	})
})
