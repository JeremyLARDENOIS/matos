import { fireEvent, screen, waitFor, within } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { renderAtPath } from '#/components/layout/test-router'
import { TaskPage } from '#/domain/tasks/feature/task-page'
import {
	AGENT_LEAD,
	AGENTS_ROUTE,
	agent,
	card,
	jsonBody,
} from '#/domain/tasks/test-fixtures'
import { clearAuth } from '#/store/auth.store'
import { mockApi, withQueryClient } from '#/test-utils/api-mock'
import { changeField, fieldValue } from '#/test-utils/select'

const EXTRA = [
	'/tasks',
	'/tasks/$taskId',
	'/agents/$agentId/{-$tab}',
	'/connectors/{-$tab}',
	'/providers',
	'/settings/integrations/github',
]
const ID = '11111111-aaaa-4000-8000-000000000001'
const RUN = '99999999-aaaa-4000-8000-000000000009'
const POST = `POST /api/v1/cards/${ID}/agent-runs`

const detail = (extra = {}, comments: unknown[] = []) => ({
	card: card(ID, { title: 'Tâche', assignee_agent_id: AGENT_LEAD, ...extra }),
	comments,
	runs: [],
})

const run = (status: string, failure?: string) => ({
	id: RUN,
	status,
	failure,
	created_at: new Date().toISOString(),
	initiated_by: 'u',
	pipeline: [],
})

const base = (card = detail()) => ({
	...AGENTS_ROUTE,
	[`GET /api/v1/cards/${ID}`]: card,
	'GET /api/v1/cards': { items: [] },
})

afterEach(() => {
	vi.unstubAllGlobals()
	clearAuth()
	document.getElementById('topbar-actions')?.remove()
})

const open = () =>
	renderAtPath(withQueryClient(<TaskPage pathId={ID} />), `/tasks/${ID}`, EXTRA)

const launch = async () => {
	fireEvent.click(await screen.findByRole('button', { name: /Relancer/ }))
	fireEvent.click(await screen.findByRole('button', { name: 'Confirmer' }))
}

describe('run agent', () => {
	it('hides the action without assignee or when done', async () => {
		mockApi(base(detail({ assignee_agent_id: undefined })))
		await open()
		await screen.findByRole('heading', { level: 1 })
		expect(screen.queryByRole('button', { name: /Relancer/ })).toBeNull()
	})

	it('hides the action for a done card', async () => {
		mockApi(base(detail({ column: 'done' })))
		await open()
		await screen.findByRole('heading', { level: 1 })
		expect(screen.queryByRole('button', { name: /Relancer/ })).toBeNull()
	})

	it('opens the dialog with writes off and posts the body', async () => {
		const fetchMock = mockApi({
			...base(),
			[POST]: { status: 202, body: { run_id: RUN } },
			[`GET /api/v1/runs/${RUN}`]: run('running'),
		})
		await open()
		fireEvent.click(await screen.findByRole('button', { name: /Relancer/ }))
		const box = await screen.findByRole('checkbox', {
			name: /Autoriser les écritures/,
		})
		expect(box.getAttribute('aria-checked')).toBe('false')
		fireEvent.click(screen.getByRole('button', { name: 'Confirmer' }))
		expect(await screen.findByText('En cours')).toBeTruthy()
		expect(
			jsonBody(fetchMock, 'POST', `/api/v1/cards/${ID}/agent-runs`),
		).toEqual({ expected_version: 3, allow_writes: false })
		await waitFor(() =>
			expect(
				(
					screen.getByRole('button', {
						name: /Relancer/,
					}) as HTMLButtonElement
				).disabled,
			).toBe(true),
		)
	})

	it('shows the not_connected message with a connectors link', async () => {
		mockApi({
			...base(),
			[POST]: {
				status: 409,
				body: {
					code: 'not_connected',
					message: "le connecteur mestier n'est pas connecté",
					status: 409,
				},
			},
		})
		await open()
		await launch()
		expect(
			await screen.findByText(/le connecteur mestier n'est pas connecté/),
		).toBeTruthy()
		const link = screen.getByRole('link', { name: 'Ouvrir les connecteurs' })
		expect(link.getAttribute('href')).toBe('/connectors/installes')
	})

	it('shows the no_provider message with a providers link', async () => {
		mockApi({
			...base(),
			[POST]: {
				status: 409,
				body: {
					code: 'no_provider',
					message: 'Aucun fournisseur LLM connecté pour votre compte',
					status: 409,
				},
			},
		})
		await open()
		await launch()
		expect(
			await screen.findByText(/Aucun fournisseur LLM connecté/),
		).toBeTruthy()
		const link = screen.getByRole('link', { name: 'Connecter un fournisseur' })
		expect(link.getAttribute('href')).toBe('/providers')
	})

	it('shows the agent_paused refusal', async () => {
		mockApi({
			...base(),
			[POST]: {
				status: 422,
				body: {
					code: 'agent_paused',
					message: "l'agent assigné est en pause",
					status: 422,
				},
			},
		})
		await open()
		await launch()
		expect(
			await screen.findByText(/L'agent assigné est en pause : reprends-le/),
		).toBeTruthy()
	})

	it('polls to success and refetches the card', async () => {
		let polls = 0
		const fetchMock = mockApi({
			...base(),
			[POST]: { status: 202, body: { run_id: RUN } },
		})
		const inner = fetchMock.getMockImplementation()
		fetchMock.mockImplementation(async (input, init) => {
			const url = new URL(String(input))
			if (
				url.pathname === `/api/v1/runs/${RUN}` &&
				(init?.method ?? 'GET') === 'GET'
			) {
				polls += 1
				return new Response(
					JSON.stringify(run(polls < 2 ? 'running' : 'succeeded')),
					{ status: 200, headers: { 'Content-Type': 'application/json' } },
				)
			}
			return (inner as NonNullable<typeof inner>)(input, init)
		})
		await open()
		await launch()
		expect(
			await screen.findByText('Terminée', {}, { timeout: 6000 }),
		).toBeTruthy()
		expect(await screen.findByText('Détails du run')).toBeTruthy()
		await waitFor(() => {
			const cardCalls = fetchMock.mock.calls.filter(
				([u, i]) =>
					new URL(String(u)).pathname === `/api/v1/cards/${ID}` &&
					((i as RequestInit | undefined)?.method ?? 'GET') === 'GET',
			)
			expect(cardCalls.length).toBeGreaterThan(1)
		})
	}, 10000)

	it('shows the failure message', async () => {
		mockApi({
			...base(),
			[POST]: { status: 202, body: { run_id: RUN } },
			[`GET /api/v1/runs/${RUN}`]: run('failed', 'quota dépassé'),
		})
		await open()
		await launch()
		expect(await screen.findByText('Échec')).toBeTruthy()
		expect(screen.getByText('quota dépassé')).toBeTruthy()
	})

	describe('on a repository', () => {
		const coder = agent(AGENT_LEAD, 'Veille légale (lead)', {
			repository_grants: ['acme/web', 'acme/api'],
		})
		const repoBase = (extra = {}) => ({
			...base(
				detail({
					title: 'Audite le dépôt acme/api',
					description: 'Sécurité et dette',
					...extra,
				}),
			),
			'GET /api/v1/team/agents': { items: [coder] },
		})

		const openDialog = async () => {
			await open()
			fireEvent.click(await screen.findByRole('button', { name: /Relancer/ }))
			return screen.findByRole('dialog')
		}

		it('preselects the repository the task names and runs a read-only audit', async () => {
			const fetchMock = mockApi({
				...repoBase(),
				[POST]: { status: 202, body: { run_id: RUN } },
				[`GET /api/v1/runs/${RUN}`]: run('running'),
			})
			const dialog = await openDialog()

			expect(
				within(dialog)
					.getByRole('radio', { name: 'Un dépôt GitHub' })
					.getAttribute('aria-checked'),
			).toBe('true')
			expect(
				fieldValue(
					within(dialog).getByRole('combobox', {
						name: 'Dépôt',
					}),
				),
			).toBe('acme/api')
			expect(
				within(dialog).getByText(
					"Audit en lecture seule : l'agent lit le code et produit un rapport.",
				),
			).toBeTruthy()

			await changeField(
				within(dialog).getByRole('textbox', { name: /Branche de base/ }),
				{ target: { value: 'develop' } },
			)
			fireEvent.click(within(dialog).getByRole('button', { name: 'Confirmer' }))

			expect(await screen.findByText('En cours')).toBeTruthy()
			expect(
				jsonBody(fetchMock, 'POST', `/api/v1/cards/${ID}/agent-runs`),
			).toEqual({
				expected_version: 3,
				allow_writes: false,
				repository: 'acme/api',
				base_branch: 'develop',
			})
		})

		describe('extra repositories', () => {
			const many = (grants: string[]) => ({
				...repoBase(),
				'GET /api/v1/team/agents': {
					items: [
						agent(AGENT_LEAD, 'Veille légale (lead)', {
							repository_grants: grants,
						}),
					],
				},
				[POST]: { status: 202, body: { run_id: RUN } },
				[`GET /api/v1/runs/${RUN}`]: run('running'),
			})

			it('lists the other repositories, never the primary', async () => {
				mockApi(many(['acme/web', 'acme/api', 'acme/docs']))
				const dialog = await openDialog()
				expect(
					within(dialog).queryByRole('checkbox', { name: 'acme/api' }),
				).toBeNull()
				expect(
					within(dialog).getByRole('checkbox', { name: 'acme/web' }),
				).toBeTruthy()
				expect(
					within(dialog).getByRole('checkbox', { name: 'acme/docs' }),
				).toBeTruthy()
				expect(within(dialog).getByText(/4 au plus/)).toBeTruthy()
				fireEvent.click(
					within(dialog).getByRole('checkbox', { name: 'acme/web' }),
				)
				await changeField(
					within(dialog).getByRole('combobox', { name: 'Dépôt' }),
					{
						target: { value: 'acme/web' },
					},
				)
				expect(
					within(dialog).queryByRole('checkbox', { name: 'acme/web' }),
				).toBeNull()
			})

			it('sends the chosen extras, and omits them when none', async () => {
				const fetchMock = mockApi(many(['acme/web', 'acme/api', 'acme/docs']))
				const dialog = await openDialog()
				fireEvent.click(
					within(dialog).getByRole('checkbox', { name: 'acme/web' }),
				)
				fireEvent.click(
					within(dialog).getByRole('checkbox', { name: 'acme/docs' }),
				)
				fireEvent.click(
					within(dialog).getByRole('button', { name: 'Confirmer' }),
				)
				await waitFor(() =>
					expect(
						jsonBody(fetchMock, 'POST', `/api/v1/cards/${ID}/agent-runs`),
					).toMatchObject({ extra_repositories: ['acme/web', 'acme/docs'] }),
				)
			})

			it('is hidden with a single grant', async () => {
				mockApi(many(['acme/api']))
				const dialog = await openDialog()
				expect(
					within(dialog).queryByText(/Autres dépôts à modifier/),
				).toBeNull()
			})

			it('stops at four extras', async () => {
				mockApi(many(['acme/api', 'o/1', 'o/2', 'o/3', 'o/4', 'o/5']))
				const dialog = await openDialog()
				for (const name of ['o/1', 'o/2', 'o/3', 'o/4']) {
					fireEvent.click(within(dialog).getByRole('checkbox', { name }))
				}
				expect(
					(
						within(dialog).getByRole('checkbox', {
							name: 'o/5',
						}) as HTMLButtonElement
					).disabled,
				).toBe(true)
			})

			it('shows the too_many_repositories refusal', async () => {
				mockApi({
					...many(['acme/web', 'acme/api']),
					[POST]: {
						status: 422,
						body: { code: 'too_many_repositories', message: 'x', status: 422 },
					},
				})
				const dialog = await openDialog()
				fireEvent.click(
					within(dialog).getByRole('button', { name: 'Confirmer' }),
				)
				expect(
					await screen.findByText(/Trop de dépôts : 4 dépôts supplémentaires/),
				).toBeTruthy()
			})
		})

		it('explains a change run when writes are allowed', async () => {
			const fetchMock = mockApi({
				...repoBase(),
				[POST]: { status: 202, body: { run_id: RUN } },
				[`GET /api/v1/runs/${RUN}`]: run('running'),
			})
			const dialog = await openDialog()

			fireEvent.click(
				within(dialog).getByRole('checkbox', {
					name: /Autoriser les écritures/,
				}),
			)
			expect(
				within(dialog).getByText(
					"L'agent pousse une branche et ouvre une PR brouillon.",
				),
			).toBeTruthy()
			fireEvent.click(within(dialog).getByRole('button', { name: 'Confirmer' }))

			await waitFor(() =>
				expect(
					jsonBody(fetchMock, 'POST', `/api/v1/cards/${ID}/agent-runs`),
				).toEqual({
					expected_version: 3,
					allow_writes: true,
					repository: 'acme/api',
				}),
			)
		})

		it('can still run with the MCP connectors', async () => {
			const fetchMock = mockApi({
				...repoBase(),
				[POST]: { status: 202, body: { run_id: RUN } },
				[`GET /api/v1/runs/${RUN}`]: run('running'),
			})
			const dialog = await openDialog()

			fireEvent.click(
				within(dialog).getByRole('radio', { name: 'Connecteurs MCP' }),
			)
			expect(
				within(dialog).queryByRole('combobox', { name: 'Dépôt' }),
			).toBeNull()
			fireEvent.click(within(dialog).getByRole('button', { name: 'Confirmer' }))

			await waitFor(() =>
				expect(
					jsonBody(fetchMock, 'POST', `/api/v1/cards/${ID}/agent-runs`),
				).toEqual({ expected_version: 3, allow_writes: false }),
			)
		})

		it('shows why the executor is disabled', async () => {
			mockApi({
				...repoBase(),
				[POST]: {
					status: 409,
					body: {
						code: 'executor_disabled',
						message:
							'les exécutions sur un dépôt sont désactivées : EXECUTOR_NAMESPACE manquant',
						status: 409,
					},
				},
			})
			const dialog = await openDialog()
			fireEvent.click(within(dialog).getByRole('button', { name: 'Confirmer' }))

			expect(
				await screen.findByText(
					/désactivées sur ce serveur : EXECUTOR_NAMESPACE manquant/,
				),
			).toBeTruthy()
		})

		it('links to the GitHub settings when GitHub is not connected', async () => {
			mockApi({
				...repoBase(),
				[POST]: {
					status: 409,
					body: {
						code: 'github_not_connected',
						message: "GitHub n'est pas connecté pour cette organisation",
						status: 409,
					},
				},
			})
			const dialog = await openDialog()
			fireEvent.click(within(dialog).getByRole('button', { name: 'Confirmer' }))

			const link = await screen.findByRole('link', {
				name: 'Ouvrir les réglages GitHub',
			})
			expect(link.getAttribute('href')).toBe('/settings/integrations/github')
		})

		it("links to the agent's access when the repository is not granted", async () => {
			mockApi({
				...repoBase(),
				[POST]: {
					status: 422,
					body: {
						code: 'repository_not_granted',
						message: "l'agent n'a pas accès au dépôt acme/api",
						status: 422,
					},
				},
			})
			const dialog = await openDialog()
			fireEvent.click(within(dialog).getByRole('button', { name: 'Confirmer' }))

			const link = await screen.findByRole('link', {
				name: "Ouvrir les accès de l'agent",
			})
			expect(link.getAttribute('href')).toBe(`/agents/${AGENT_LEAD}/connectors`)
		})

		it('shows one link per pull request a run comment cites', async () => {
			mockApi(
				base(
					detail({}, [
						{
							id: 'c1',
							card_id: ID,
							author_subject: 'u',
							author_actor: 'agent:veille légale (lead)',
							body: 'Deux PR : https://github.com/acme/api/pull/12 et https://github.com/acme/web/pull/4',
							created_at: new Date().toISOString(),
						},
					]),
				),
			)
			await open()
			expect(
				await screen.findByRole('link', {
					name: /Ouvrir la pull request acme\/api#12/,
				}),
			).toBeTruthy()
			expect(
				screen.getByRole('link', {
					name: /Ouvrir la pull request acme\/web#4/,
				}),
			).toBeTruthy()
		})

		it('shows the pull request a run comment cites', async () => {
			mockApi(
				base(
					detail({}, [
						{
							id: 'c1',
							card_id: ID,
							author_subject: 'u',
							author_actor: 'agent:veille légale (lead)',
							body: 'Claude Code a ouvert une pull request en brouillon : https://github.com/acme/api/pull/12\n\nCorrige la dette.',
							created_at: new Date().toISOString(),
						},
					]),
				),
			)
			await open()

			const chip = await screen.findByRole('link', {
				name: /Ouvrir la pull request acme\/api#12/,
			})
			expect(chip.getAttribute('href')).toBe(
				'https://github.com/acme/api/pull/12',
			)
			expect(
				screen
					.getByRole('link', { name: 'https://github.com/acme/api/pull/12' })
					.getAttribute('target'),
			).toBe('_blank')
		})
	})
})
