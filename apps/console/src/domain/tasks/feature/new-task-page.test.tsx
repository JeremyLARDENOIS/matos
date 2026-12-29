import { fireEvent, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { renderAtPath } from '#/components/layout/test-router'
import { NewTaskPage } from '#/domain/tasks/feature/new-task-page'
import {
	AGENT_LEAD,
	AGENT_SUB,
	AGENTS_ROUTE,
	agent,
	card,
	jsonBody,
} from '#/domain/tasks/test-fixtures'
import { clearAuth } from '#/store/auth.store'
import { mockApi, withQueryClient } from '#/test-utils/api-mock'
import { HARNESS_ROUTES } from '#/test-utils/harnesses'

const EXTRA = [
	'/tasks',
	'/tasks/$taskId',
	'/tasks/nouvelle',
	'/settings/integrations/github',
]
const CREATED = card('44444444-dddd-4000-8000-000000000004')

const BASE = {
	...AGENTS_ROUTE,
	'GET /api/v1/organization/default-agent': { agent_id: AGENT_LEAD },
	'GET /api/v1/projects': { items: [] },
	'POST /api/v1/cards': { status: 201, body: CREATED },
}

const ONE_AGENT = {
	...BASE,
	'GET /api/v1/team/agents': {
		items: [agent(AGENT_LEAD, 'Veille légale (lead)')],
	},
}

beforeEach(() => {
	URL.createObjectURL = vi.fn(() => 'blob:preview')
	URL.revokeObjectURL = vi.fn()
})

afterEach(() => {
	vi.unstubAllGlobals()
	clearAuth()
})

const render = (agentId?: string) =>
	renderAtPath(
		withQueryClient(<NewTaskPage agentId={agentId} />),
		'/tasks/nouvelle',
		EXTRA,
	)

const repository = (name: string) => ({
	full_name: `acme/${name}`,
	html_url: `https://github.com/acme/${name}`,
	name,
	owner: 'acme',
	private: false,
})

const GITHUB = {
	'GET /api/v1/integrations/github': {
		app: null,
		installation: { account_login: 'acme' },
	},
	'GET /api/v1/integrations/github/repositories': {
		repositories: [repository('web'), repository('api')],
	},
}

async function openRepositories(user: ReturnType<typeof userEvent.setup>) {
	await user.click(
		await screen.findByRole('button', {
			name: 'Ajouter un fichier, un projet ou des dépôts',
		}),
	)
	await user.click(await screen.findByRole('menuitem', { name: /Dépôts/ }))
}

async function write(text: string) {
	fireEvent.change(
		await screen.findByRole('textbox', { name: /^Que veux-tu confier/ }),
		{
			target: { value: text },
		},
	)
}

describe('NewTaskPage', () => {
	it('starts with the default agent of the organization', async () => {
		mockApi(ONE_AGENT)
		await render()
		expect(
			await screen.findByRole('heading', {
				name: 'Que veux-tu confier à Veille légale (lead) ?',
			}),
		).toBeTruthy()
	})

	it('sends the request to the agent, titled with its first six words', async () => {
		const fetchMock = mockApi(ONE_AGENT)
		const { router } = await render()
		await write('Donne moi les 3 derniers commits de chaque repository')
		await waitFor(() =>
			expect(
				screen
					.getByRole('button', { name: /^Envoyer/ })
					.hasAttribute('disabled'),
			).toBe(false),
		)
		fireEvent.click(screen.getByRole('button', { name: /^Envoyer/ }))
		await waitFor(() =>
			expect(jsonBody(fetchMock, 'POST', '/api/v1/cards')).toEqual({
				title: 'Donne moi les 3 derniers commits…',
				description: 'Donne moi les 3 derniers commits de chaque repository',
				priority: 'normal',
				assignee_agent_id: AGENT_LEAD,
				project_id: null,
				parent_id: null,
				repository: null,
			}),
		)
		await waitFor(() =>
			expect(router.state.location.pathname).toContain('/tasks/'),
		)
	})

	it('sends with Enter and keeps Shift+Enter for a new line', async () => {
		const fetchMock = mockApi(BASE)
		await render()
		await write('Auditer')
		const input = screen.getByRole('textbox', { name: /^Que veux-tu confier/ })
		await waitFor(() =>
			expect(
				screen
					.getByRole('button', { name: /^Envoyer/ })
					.hasAttribute('disabled'),
			).toBe(false),
		)
		fireEvent.keyDown(input, { key: 'Enter', shiftKey: true })
		expect(jsonBody(fetchMock, 'POST', '/api/v1/cards')).toBeUndefined()
		fireEvent.keyDown(input, { key: 'Enter' })
		await waitFor(() =>
			expect(jsonBody(fetchMock, 'POST', '/api/v1/cards')).toMatchObject({
				title: 'Auditer',
			}),
		)
	})

	it('prefers the agent in the URL over the default one', async () => {
		mockApi({
			...BASE,
			'GET /api/v1/team/agents': {
				items: [agent(AGENT_LEAD, 'Auditeur'), agent('a-other', 'Registre')],
			},
		})
		await render('a-other')
		expect(
			await screen.findByRole('heading', {
				name: 'Que veux-tu confier à Registre ?',
			}),
		).toBeTruthy()
	})

	it('picks any repository of the installation, the granted ones first', async () => {
		const fetchMock = mockApi({
			...BASE,
			...GITHUB,
			'GET /api/v1/team/agents': {
				items: [
					agent(AGENT_LEAD, 'Auditeur', {
						repository_grants: ['acme/api'],
					}),
				],
			},
		})
		const user = userEvent.setup()
		await render()
		await write('Auditer')
		await openRepositories(user)
		const granted = await screen.findByRole('group', {
			name: 'Autorisés pour Auditeur',
		})
		expect(granted.textContent).toBe('Autorisés pour Auditeuracme/api')
		expect(
			screen.getByText(
				'Sans choix, Auditeur travaille sur ses dépôts autorisés.',
			),
		).toBeTruthy()
		fireEvent.click(
			await screen.findByRole('menuitemcheckbox', { name: 'acme/api' }),
		)
		expect(
			await screen.findByText(/Choix valable pour cette tâche seulement/),
		).toBeTruthy()
		fireEvent.click(
			await screen.findByRole('menuitemcheckbox', { name: 'acme/web' }),
		)
		await user.keyboard('{Escape}')
		await waitFor(() =>
			expect(
				screen
					.getByRole('button', { name: /^Envoyer/ })
					.hasAttribute('disabled'),
			).toBe(false),
		)
		fireEvent.click(screen.getByRole('button', { name: /^Envoyer/ }))
		await waitFor(() =>
			expect(jsonBody(fetchMock, 'POST', '/api/v1/cards')).toMatchObject({
				repository: 'acme/api',
				extra_repositories: ['acme/web'],
			}),
		)
	})

	it('offers the repositories to an agent granted none', async () => {
		const fetchMock = mockApi({ ...ONE_AGENT, ...GITHUB })
		const user = userEvent.setup()
		await render()
		await write('Auditer')
		await openRepositories(user)
		fireEvent.click(
			await screen.findByRole('menuitemcheckbox', { name: 'acme/web' }),
		)
		await user.keyboard('{Escape}')
		fireEvent.click(await screen.findByRole('button', { name: /^Envoyer/ }))
		await waitFor(() =>
			expect(jsonBody(fetchMock, 'POST', '/api/v1/cards')).toMatchObject({
				repository: 'acme/web',
			}),
		)
	})

	it('says GitHub is not connected instead of greying the entry out', async () => {
		mockApi({
			...ONE_AGENT,
			'GET /api/v1/integrations/github': { app: null, installation: null },
		})
		const user = userEvent.setup()
		await render()
		await openRepositories(user)
		expect(
			await screen.findByText("GitHub n'est pas connecté à l'organisation."),
		).toBeTruthy()
		expect(
			screen.getByRole('menuitem', { name: 'Connecter GitHub' }),
		).toBeTruthy()
	})

	it('shows the API error when the creation fails', async () => {
		mockApi({
			...BASE,
			'POST /api/v1/cards': {
				status: 422,
				body: { code: 'invalid', message: 'x', status: 422 },
			},
		})
		await render()
		await write('X')
		await waitFor(() =>
			expect(
				screen
					.getByRole('button', { name: /^Envoyer/ })
					.hasAttribute('disabled'),
			).toBe(false),
		)
		fireEvent.click(screen.getByRole('button', { name: /^Envoyer/ }))
		expect(
			await screen.findByText('Les informations de la tâche sont invalides.'),
		).toBeTruthy()
	})

	describe('attachments', () => {
		const STORED = {
			id: 'att-1',
			name: 'photo.png',
			media_type: 'image/png',
			size_bytes: 3,
			created_at: '2026-11-01T00:00:00Z',
		}
		const png = () => new File(['x'], 'photo.png', { type: 'image/png' })
		const UPLOAD = { 'POST /api/v1/attachments': { status: 201, body: STORED } }

		const pick = async (files: File[] = [png()]) => {
			const user = userEvent.setup()
			await user.click(
				await screen.findByRole('button', {
					name: 'Ajouter un fichier, un projet ou des dépôts',
				}),
			)
			expect(
				await screen.findByRole('menuitem', { name: 'Ajouter des fichiers' }),
			).toBeTruthy()
			await user.keyboard('{Escape}')
			fireEvent.change(screen.getByLabelText('Choisir des fichiers'), {
				target: { files },
			})
		}

		const refusal = (status: number, code: string) => ({
			'POST /api/v1/attachments': {
				status,
				body: { code, message: 'x', status },
			},
		})

		it('offers files in the plus menu and shows a chip above the input', async () => {
			mockApi({ ...BASE, ...UPLOAD })
			await render()
			await pick()
			const chips = await screen.findByRole('list', { name: 'Pièces jointes' })
			expect(
				chips.compareDocumentPosition(
					screen.getByRole('textbox', { name: /^Que veux-tu confier/ }),
				) & Node.DOCUMENT_POSITION_FOLLOWING,
			).toBeTruthy()
			expect(screen.getByRole('img', { name: 'photo.png' })).toBeTruthy()
			expect(
				screen.getByRole('button', { name: 'Retirer photo.png' }),
			).toBeTruthy()
		})

		it('accepts only the supported formats in the picker', async () => {
			mockApi(BASE)
			await render()
			await pick([])
			expect(
				screen.getByLabelText('Choisir des fichiers').getAttribute('accept'),
			).toBe(
				'application/pdf,.mp3,.m4a,.wav,.webm,.ogg,.aac,.mp4,image/png,image/jpeg,image/webp',
			)
		})

		it('sends the ids of the uploaded files with the task', async () => {
			const fetchMock = mockApi({ ...BASE, ...UPLOAD })
			await render()
			await pick()
			await write('Regarde cette image')
			await waitFor(() =>
				expect(
					screen
						.getByRole('button', { name: /^Envoyer/ })
						.hasAttribute('disabled'),
				).toBe(false),
			)
			fireEvent.click(screen.getByRole('button', { name: /^Envoyer/ }))
			await waitFor(() =>
				expect(jsonBody(fetchMock, 'POST', '/api/v1/cards')).toMatchObject({
					attachment_ids: ['att-1'],
				}),
			)
		})

		it('does not send attachment_ids without files', async () => {
			const fetchMock = mockApi(BASE)
			await render()
			await write('Auditer')
			await waitFor(() =>
				expect(
					screen
						.getByRole('button', { name: /^Envoyer/ })
						.hasAttribute('disabled'),
				).toBe(false),
			)
			fireEvent.click(screen.getByRole('button', { name: /^Envoyer/ }))
			await waitFor(() =>
				expect(jsonBody(fetchMock, 'POST', '/api/v1/cards')).toBeDefined(),
			)
			expect(jsonBody(fetchMock, 'POST', '/api/v1/cards')).not.toHaveProperty(
				'attachment_ids',
			)
		})

		it('disables sending while an upload is pending', async () => {
			let release: () => void = () => {}
			const fetchMock = mockApi({ ...BASE, ...UPLOAD })
			const real = fetchMock.getMockImplementation()
			fetchMock.mockImplementation(async (input, init) => {
				if (init?.method === 'POST' && String(input).endsWith('/attachments')) {
					await new Promise<void>((resolve) => {
						release = resolve
					})
				}
				return real?.(input, init) as Promise<Response>
			})
			await render()
			await write('Auditer')
			await pick()
			const send = screen.getByRole('button', { name: /^Envoyer/ })
			await waitFor(() => expect(send.hasAttribute('disabled')).toBe(true))
			expect(await screen.findByText('Envoi de photo.png…')).toBeTruthy()
			release()
			await waitFor(() => expect(send.hasAttribute('disabled')).toBe(false))
		})

		it('says the file is too large, with the limit of the organization', async () => {
			mockApi({
				...BASE,
				...refusal(413, 'attachment_too_large'),
				'GET /api/v1/organization/attachment-limit': { max_bytes: 10485760 },
			})
			await render()
			await pick()
			expect(
				await screen.findByText(
					'photo.png : Fichier trop volumineux : 10 Mio au maximum.',
				),
			).toBeTruthy()
		})

		it('says the format is not supported', async () => {
			mockApi({
				...BASE,
				...refusal(415, 'attachment_type_unsupported'),
			})
			await render()
			await pick([new File(['x'], 'anim.gif', { type: 'image/gif' })])
			expect(
				await screen.findByText(
					'anim.gif : Format non pris en charge : PDF, PNG, JPEG, WebP, MP3, M4A, WAV, OGG, AAC, MP4 ou WebM.',
				),
			).toBeTruthy()
		})

		it('removes a chip and deletes the stored file', async () => {
			const fetchMock = mockApi({
				...BASE,
				...UPLOAD,
				'DELETE /api/v1/attachments/att-1': { status: 204, body: undefined },
			})
			await render()
			await pick()
			await screen.findByRole('img', { name: 'photo.png' })
			await waitFor(() =>
				expect(screen.queryByText('Envoi de photo.png…')).toBeNull(),
			)
			fireEvent.click(screen.getByRole('button', { name: 'Retirer photo.png' }))
			expect(screen.queryByRole('img', { name: 'photo.png' })).toBeNull()
			await waitFor(() =>
				expect(
					fetchMock.mock.calls.some(
						([url, init]) =>
							String(url).endsWith('/attachments/att-1') &&
							init?.method === 'DELETE',
					),
				).toBe(true),
			)
		})

		it('takes files dropped on the composer', async () => {
			mockApi({ ...BASE, ...UPLOAD })
			await render()
			fireEvent.drop(screen.getByRole('form', { name: 'Nouvelle tâche' }), {
				dataTransfer: { files: [png()], types: ['Files'] },
			})
			expect(await screen.findByRole('img', { name: 'photo.png' })).toBeTruthy()
		})

		it('takes files pasted into the input', async () => {
			mockApi({ ...BASE, ...UPLOAD })
			await render()
			fireEvent.paste(
				await screen.findByRole('textbox', { name: /^Que veux-tu confier/ }),
				{
					clipboardData: { files: [png()], types: ['Files'] },
				},
			)
			expect(await screen.findByRole('img', { name: 'photo.png' })).toBeTruthy()
		})
	})

	describe('Automatique', () => {
		it('is the default from two usable specialized agents and sends auto', async () => {
			const fetchMock = mockApi(BASE)
			await render()
			expect(
				await screen.findByRole('button', { name: 'Agent : Automatique' }),
			).toBeTruthy()
			expect(
				screen.getByRole('heading', {
					name: 'Que veux-tu confier à ton équipe ?',
				}),
			).toBeTruthy()
			await write('Réduis les allocations du parser Rust')
			await waitFor(() =>
				expect(
					screen
						.getByRole('button', { name: 'Envoyer' })
						.hasAttribute('disabled'),
				).toBe(false),
			)
			fireEvent.click(screen.getByRole('button', { name: 'Envoyer' }))
			await waitFor(() =>
				expect(jsonBody(fetchMock, 'POST', '/api/v1/cards')).toMatchObject({
					assignee_agent_id: 'auto',
					description: 'Réduis les allocations du parser Rust',
				}),
			)
		})

		it('comes first in the agent menu and gives way to a picked agent', async () => {
			const fetchMock = mockApi(BASE)
			const user = userEvent.setup()
			await render()
			await user.click(
				await screen.findByRole('button', { name: 'Agent : Automatique' }),
			)
			const items = await screen.findAllByRole('menuitemradio')
			expect(items[0]?.textContent).toMatch(/^Automatique/)
			await user.click(screen.getByRole('menuitemradio', { name: /Registre/ }))
			await write('Auditer')
			await waitFor(() =>
				expect(
					screen
						.getByRole('button', { name: 'Envoyer à Registre' })
						.hasAttribute('disabled'),
				).toBe(false),
			)
			fireEvent.click(
				screen.getByRole('button', { name: 'Envoyer à Registre' }),
			)
			await waitFor(() =>
				expect(jsonBody(fetchMock, 'POST', '/api/v1/cards')).toMatchObject({
					assignee_agent_id: AGENT_SUB,
				}),
			)
		})

		it('is not offered with a single usable agent, a paused one aside', async () => {
			mockApi({
				...BASE,
				'GET /api/v1/organization/default-agent': { agent_id: null },
				'GET /api/v1/team/agents': {
					items: [
						agent(AGENT_LEAD, 'Veille légale (lead)'),
						agent(AGENT_SUB, 'Registre', { paused: true }),
					],
				},
			})
			const user = userEvent.setup()
			await render()
			await user.click(
				await screen.findByRole('button', {
					name: 'Agent : Veille légale (lead)',
				}),
			)
			await screen.findAllByRole('menuitemradio')
			expect(
				screen.queryByRole('menuitemradio', { name: /Automatique/ }),
			).toBeNull()
		})
	})

	describe('without a specialized agent', () => {
		const GENERALIST = 'a0000000-0000-4000-8000-0000000000ff'
		const WITH_GENERALIST = {
			...BASE,
			...HARNESS_ROUTES,
			'GET /api/v1/team/agents': {
				items: [
					agent(AGENT_LEAD, 'Veille légale (lead)'),
					agent(GENERALIST, 'Généraliste', {
						generalist: true,
						model: 'claude-sonnet-5-5',
					}),
				],
			},
		}

		const pickModel = async (model: string | RegExp) => {
			const user = userEvent.setup()
			await user.click(await screen.findByRole('button', { name: /^Agent : / }))
			expect(
				screen.queryByRole('menuitemradio', { name: /Généraliste/ }),
			).toBeNull()
			await user.click(
				await screen.findByRole('menuitem', {
					name: /Généraliste.*Sans agent spécialisé/,
				}),
			)
			fireEvent.click(await screen.findByRole('menuitemradio', { name: model }))
		}

		const send = async () => {
			await waitFor(() =>
				expect(
					screen
						.getByRole('button', { name: /^Envoyer/ })
						.hasAttribute('disabled'),
				).toBe(false),
			)
			fireEvent.click(screen.getByRole('button', { name: /^Envoyer/ }))
		}

		it('sends the task to the Généraliste with the chosen model', async () => {
			const fetchMock = mockApi(WITH_GENERALIST)
			await render()
			await write('Résume ce ticket')
			await pickModel('gpt-6-sol')

			expect(
				await screen.findByRole('button', {
					name: 'Retirer Modèle : gpt-6-sol',
				}),
			).toBeTruthy()
			await send()
			await waitFor(() =>
				expect(jsonBody(fetchMock, 'POST', '/api/v1/cards')).toMatchObject({
					assignee_agent_id: GENERALIST,
					model: 'gpt-6-sol',
				}),
			)
		})

		it('keeps the own model of the Généraliste with Auto', async () => {
			const fetchMock = mockApi(WITH_GENERALIST)
			await render()
			await write('Résume ce ticket')
			await pickModel('gpt-6-sol')
			await pickModel(/^Auto.*claude-sonnet-5-5/)

			expect(
				screen.queryByRole('button', { name: /^Retirer Modèle/ }),
			).toBeNull()
			await send()
			await waitFor(() =>
				expect(jsonBody(fetchMock, 'POST', '/api/v1/cards')).toMatchObject({
					assignee_agent_id: GENERALIST,
				}),
			)
			expect(jsonBody(fetchMock, 'POST', '/api/v1/cards')).not.toHaveProperty(
				'model',
			)
		})

		it('finds the Généraliste with the search', async () => {
			mockApi(WITH_GENERALIST)
			const user = userEvent.setup()
			await render()
			await user.click(await screen.findByRole('button', { name: /^Agent : / }))
			await user.type(screen.getByLabelText('Rechercher un agent'), 'general')
			expect(
				await screen.findByRole('menuitem', { name: /Généraliste/ }),
			).toBeTruthy()
			expect(screen.queryAllByRole('menuitemradio')).toHaveLength(0)
		})

		it('offers only the models of a connected provider', async () => {
			mockApi(WITH_GENERALIST)
			const user = userEvent.setup()
			await render()
			await user.click(await screen.findByRole('button', { name: /^Agent : / }))
			await user.click(
				await screen.findByRole('menuitem', {
					name: /Généraliste.*Sans agent spécialisé/,
				}),
			)
			expect(
				await screen.findByRole('menuitemradio', { name: 'gpt-6-mini' }),
			).toBeTruthy()
			expect(
				screen.queryByRole('menuitemradio', { name: 'claude-sonnet-5-5' }),
			).toBeNull()
		})

		it('drops the model when its chip is removed', async () => {
			const fetchMock = mockApi(WITH_GENERALIST)
			await render()
			await write('Résume ce ticket')
			await pickModel('gpt-6-sol')
			fireEvent.click(
				await screen.findByRole('button', {
					name: 'Retirer Modèle : gpt-6-sol',
				}),
			)
			await send()
			await waitFor(() =>
				expect(jsonBody(fetchMock, 'POST', '/api/v1/cards')).toBeDefined(),
			)
			expect(jsonBody(fetchMock, 'POST', '/api/v1/cards')).not.toHaveProperty(
				'model',
			)
		})

		it('says the model is served by no connected provider', async () => {
			mockApi({
				...WITH_GENERALIST,
				'POST /api/v1/cards': {
					status: 422,
					body: { code: 'model_not_available', message: 'x', status: 422 },
				},
			})
			await render()
			await write('Résume ce ticket')
			await pickModel('gpt-6-sol')
			await send()
			expect(
				await screen.findByText(
					"Ce modèle n'est servi par aucun fournisseur connecté.",
				),
			).toBeTruthy()
		})
	})
})
