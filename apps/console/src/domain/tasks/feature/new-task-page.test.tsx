import { fireEvent, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { renderAtPath } from '#/components/layout/test-router'
import { NewTaskPage } from '#/domain/tasks/feature/new-task-page'
import {
	AGENT_LEAD,
	AGENTS_ROUTE,
	agent,
	card,
	jsonBody,
} from '#/domain/tasks/test-fixtures'
import { clearAuth } from '#/store/auth.store'
import { mockApi, withQueryClient } from '#/test-utils/api-mock'

const EXTRA = ['/tasks', '/tasks/$taskId', '/tasks/nouvelle']
const CREATED = card('44444444-dddd-4000-8000-000000000004')

const BASE = {
	...AGENTS_ROUTE,
	'GET /api/v1/organization/default-agent': { agent_id: AGENT_LEAD },
	'GET /api/v1/projects': { items: [] },
	'POST /api/v1/cards': { status: 201, body: CREATED },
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

async function write(text: string) {
	fireEvent.change(await screen.findByLabelText('Demande'), {
		target: { value: text },
	})
}

describe('NewTaskPage', () => {
	it('starts with the default agent of the organization', async () => {
		mockApi(BASE)
		await render()
		expect(
			await screen.findByRole('heading', {
				name: 'Que veux-tu confier à Veille légale (lead) ?',
			}),
		).toBeTruthy()
	})

	it('sends the request to the agent, titled with its first six words', async () => {
		const fetchMock = mockApi(BASE)
		const { router } = await render()
		await write('Donne moi les 3 derniers commits de chaque repository')
		await waitFor(() =>
			expect(
				screen
					.getByRole('button', { name: 'Envoyer' })
					.hasAttribute('disabled'),
			).toBe(false),
		)
		fireEvent.click(screen.getByRole('button', { name: 'Envoyer' }))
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
		const input = screen.getByLabelText('Demande')
		await waitFor(() =>
			expect(
				screen
					.getByRole('button', { name: 'Envoyer' })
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

	it('picks the repositories from the plus menu', async () => {
		const fetchMock = mockApi({
			...BASE,
			'GET /api/v1/team/agents': {
				items: [
					agent(AGENT_LEAD, 'Auditeur', {
						repository_grants: ['acme/web', 'acme/api'],
					}),
				],
			},
		})
		const user = userEvent.setup()
		await render()
		await write('Auditer')
		await user.click(
			await screen.findByRole('button', {
				name: 'Ajouter un fichier, un projet ou des dépôts',
			}),
		)
		await user.click(await screen.findByRole('menuitem', { name: /Dépôts/ }))
		fireEvent.click(
			await screen.findByRole('menuitemcheckbox', { name: 'acme/api' }),
		)
		fireEvent.click(
			await screen.findByRole('menuitemcheckbox', { name: 'acme/web' }),
		)
		await user.keyboard('{Escape}')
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
				repository: 'acme/api',
				extra_repositories: ['acme/web'],
			}),
		)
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
					.getByRole('button', { name: 'Envoyer' })
					.hasAttribute('disabled'),
			).toBe(false),
		)
		fireEvent.click(screen.getByRole('button', { name: 'Envoyer' }))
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
				chips.compareDocumentPosition(screen.getByLabelText('Demande')) &
					Node.DOCUMENT_POSITION_FOLLOWING,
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
			).toBe('application/pdf,image/png,image/jpeg,image/webp')
		})

		it('sends the ids of the uploaded files with the task', async () => {
			const fetchMock = mockApi({ ...BASE, ...UPLOAD })
			await render()
			await pick()
			await write('Regarde cette image')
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
						.getByRole('button', { name: 'Envoyer' })
						.hasAttribute('disabled'),
				).toBe(false),
			)
			fireEvent.click(screen.getByRole('button', { name: 'Envoyer' }))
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
			const send = screen.getByRole('button', { name: 'Envoyer' })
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
					'anim.gif : Format non pris en charge : PDF, PNG, JPEG ou WebP.',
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
			fireEvent.paste(await screen.findByLabelText('Demande'), {
				clipboardData: { files: [png()], types: ['Files'] },
			})
			expect(await screen.findByRole('img', { name: 'photo.png' })).toBeTruthy()
		})
	})
})
