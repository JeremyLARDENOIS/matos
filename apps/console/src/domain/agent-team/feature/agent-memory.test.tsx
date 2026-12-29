import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, describe, expect, it, vi } from 'vitest'
import type { Schemas } from '#/api/api.client'
import { renderAtPath } from '#/components/layout/test-router'
import { AgentDetailPage } from '#/domain/agent-team/feature/agent-detail-page'
import { clearAuth } from '#/store/auth.store'
import { mockApi, withQueryClient } from '#/test-utils/api-mock'
import { DEV, teamRoutes } from '#/test-utils/team-agents'

const EXTRA = ['/agents/$agentId/{-$tab}']
const MEMORY_PATH = `/api/v1/team/agents/${DEV.id}/memory`
const STORED: Schemas.TeamAgentMemoryResponse = {
	content:
		'## Appris automatiquement\n- Tests : `make test`\n- Commits en anglais',
	updated_by: 'agent:0190-run',
	updated_at: new Date(Date.now() - 3 * 3600 * 1000).toISOString(),
}

async function open(memory: Schemas.TeamAgentMemoryResponse) {
	const fetchMock = mockApi({
		...teamRoutes(DEV),
		[`GET ${MEMORY_PATH}`]: memory,
		[`PUT ${MEMORY_PATH}`]: { ...memory, updated_by: 'user-1' },
		'GET /api/v1/cards': { items: [] },
		'GET /api/v1/runs/active': { items: [] },
	})
	await renderAtPath(
		withQueryClient(<AgentDetailPage agentId={DEV.id} tab="memory" />),
		`/agents/${DEV.id}`,
		EXTRA,
	)
	return fetchMock
}

function putBodies(fetchMock: ReturnType<typeof mockApi>) {
	return fetchMock.mock.calls
		.filter(([, init]) => init?.method === 'PUT')
		.map(([, init]) => JSON.parse(String(init?.body)))
}

describe('agent memory', () => {
	afterEach(() => {
		vi.unstubAllGlobals()
		clearAuth()
	})

	it('shows each line with who wrote last, and a deleted line is saved away', async () => {
		const user = userEvent.setup()
		const fetchMock = await open(STORED)

		const list = await screen.findByRole('list', {
			name: 'Lignes de la mémoire',
		})
		const items = within(list).getAllByRole('listitem')
		expect(items.map((item) => item.textContent)).toEqual([
			expect.stringContaining('## Appris automatiquement'),
			expect.stringContaining('- Tests : `make test`'),
			expect.stringContaining('- Commits en anglais'),
		])
		expect(
			screen.getByText('Mis à jour par une exécution · il y a 3 h'),
		).toBeTruthy()

		await user.click(
			screen.getByRole('button', {
				name: 'Supprimer la ligne « - Tests : `make test` »',
			}),
		)

		await waitFor(() =>
			expect(putBodies(fetchMock)).toEqual([
				{ content: '## Appris automatiquement\n- Commits en anglais' },
			]),
		)
		expect(await screen.findByText('Ligne supprimée')).toBeTruthy()
	})

	it('edits the whole memory in a text area', async () => {
		const user = userEvent.setup()
		const fetchMock = await open(STORED)

		await user.click(await screen.findByRole('button', { name: 'Éditer' }))
		const area = screen.getByRole('textbox', { name: 'Mémoire' })
		expect((area as HTMLTextAreaElement).value).toBe(STORED.content)
		await user.clear(area)
		await user.type(area, '- pnpm 9')
		await user.click(screen.getByRole('button', { name: 'Enregistrer' }))

		await waitFor(() =>
			expect(putBodies(fetchMock)).toEqual([{ content: '- pnpm 9' }]),
		)
		expect(await screen.findByText('Mémoire enregistrée')).toBeTruthy()
		expect(screen.queryByRole('textbox', { name: 'Mémoire' })).toBeNull()
	})

	it('says when the memory is still empty', async () => {
		await open({ content: '', updated_by: null, updated_at: null })

		expect(await screen.findByText('Mémoire vide')).toBeTruthy()
		expect(screen.queryByText(/Mis à jour par/)).toBeNull()
	})
})
