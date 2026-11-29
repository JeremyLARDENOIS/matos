import { fireEvent, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, describe, expect, it, vi } from 'vitest'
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
				name: 'Ajouter un projet ou des dépôts',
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
})
