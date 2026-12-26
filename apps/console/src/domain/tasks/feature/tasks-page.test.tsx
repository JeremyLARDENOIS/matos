import { fireEvent, screen, waitFor, within } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { renderAtPath } from '#/components/layout/test-router'
import { TasksPage } from '#/domain/tasks/feature/tasks-page'
import type { TasksSearch } from '#/domain/tasks/task-search'
import {
	AGENT_LEAD,
	AGENTS_ROUTE,
	card,
	jsonBody,
} from '#/domain/tasks/test-fixtures'
import { FALLBACK_REFETCH_MS } from '#/lib/realtime'
import { clearAuth } from '#/store/auth.store'
import { mockApi, withQueryClient } from '#/test-utils/api-mock'
import { changeField } from '#/test-utils/select'

const EXTRA = [
	'/tasks',
	'/tasks/$taskId',
	'/tasks/nouvelle',
	'/agents/$agentId/{-$tab}',
]

const ID_A = '11111111-aaaa-4000-8000-000000000001'
const ID_B = '22222222-bbbb-4000-8000-000000000002'
const ID_C = '33333333-cccc-4000-8000-000000000003'

const BASE = {
	...AGENTS_ROUTE,
	'GET /api/v1/projects': {
		items: [
			{
				project: {
					id: 'p1',
					name: 'Site vitrine',
					description: '',
					aliases: [],
					archived: false,
					created_at: '2026-11-01T00:00:00Z',
					updated_at: '2026-11-01T00:00:00Z',
					created_by: 'u',
				},
				open_cards: 1,
			},
		],
	},
	'GET /api/v1/cards': {
		items: [
			card(ID_A, {
				title: 'Alpha',
				column: 'in_progress',
				assignee_agent_id: AGENT_LEAD,
				project: { id: 'p1', name: 'Site vitrine' },
			}),
			card(ID_B, { title: 'Beta', column: 'todo' }),
			card(ID_C, { title: 'Gamma', column: 'done' }),
		],
	},
}

afterEach(() => {
	vi.useRealTimers()
	vi.unstubAllGlobals()
	clearAuth()
})

const render = (search: Partial<TasksSearch> = {}) =>
	renderAtPath(
		withQueryClient(<TasksPage search={{ vue: 'liste', q: '', ...search }} />),
		'/tasks',
		EXTRA,
	)

describe('TasksPage', () => {
	it('lists the cards grouped by column with short ids and agents', async () => {
		mockApi(BASE)
		await render()
		expect(await screen.findByText('Alpha')).toBeTruthy()
		expect(screen.getByRole('heading', { name: 'Tâches' })).toBeTruthy()
		expect(
			screen.getByText("Ce que tes agents font, et ce qu'ils te proposent."),
		).toBeTruthy()
		expect(screen.getByText('3 tâches')).toBeTruthy()
		expect(screen.getByText('11111111')).toBeTruthy()
		expect(screen.getByRole('region', { name: 'En cours' })).toBeTruthy()
		expect(screen.getByRole('region', { name: 'Terminées' })).toBeTruthy()
		expect(screen.queryByRole('region', { name: 'À valider' })).toBeNull()
		expect(
			screen.getByRole('link', { name: 'Alpha' }).getAttribute('href'),
		).toBe(`/tasks/${ID_A}`)
		await waitFor(() => expect(screen.getByText('Veille légale')).toBeTruthy())
		expect(
			screen.getByRole('link', { name: 'Liste' }).getAttribute('aria-current'),
		).toBe('page')
	})

	it('renders the board with the four real columns', async () => {
		mockApi(BASE)
		await render({ vue: 'tableau' })
		await screen.findByText('Alpha')
		const columns = screen.getAllByRole('region').map((r) => r.ariaLabel)
		expect(columns).toEqual(['À valider', 'En cours', 'À faire', 'Terminées'])
		expect(screen.getAllByText('Aucune tâche')).toHaveLength(1)
		expect(
			screen
				.getByRole('link', { name: 'Tableau' })
				.getAttribute('aria-current'),
		).toBe('page')
	})

	it('moves a card between columns without a reload', async () => {
		vi.useFakeTimers({ shouldAdvanceTime: true })
		const routes: Record<string, unknown> = { ...BASE }
		mockApi(routes)
		await render({ vue: 'tableau' })
		await screen.findByText('Beta')
		const column = (name: string) =>
			within(screen.getByRole('region', { name }))
		expect(column('À faire').getByText('Beta')).toBeTruthy()

		routes['GET /api/v1/cards'] = {
			items: [
				card(ID_B, { title: 'Beta', column: 'in_progress', version: 2 }),
				card(ID_C, { title: 'Delta', column: 'proposed' }),
			],
		}
		await vi.advanceTimersByTimeAsync(FALLBACK_REFETCH_MS)
		await waitFor(() =>
			expect(column('En cours').getByText('Beta')).toBeTruthy(),
		)
		expect(column('À valider').getByText('Delta')).toBeTruthy()
		expect(screen.queryByText('Alpha')).toBeNull()
	})

	it.each(['liste', 'tableau'] as const)(
		'marks the cards an agent works on in the %s view',
		async (vue) => {
			mockApi({
				...BASE,
				'GET /api/v1/runs/active': {
					items: [{ run: { id: 'r1', card_id: ID_A } }],
				},
			})
			await render({ vue })
			const marks = await screen.findAllByText('Agent en cours')
			expect(marks).toHaveLength(1)
			expect(
				within(screen.getByRole('region', { name: 'En cours' })).getByText(
					'Agent en cours',
				),
			).toBeTruthy()
		},
	)

	it('keeps the ages up to date while the page stays open', async () => {
		vi.useFakeTimers({ shouldAdvanceTime: true })
		vi.setSystemTime('2026-12-01T10:00:00Z')
		mockApi({
			...BASE,
			'GET /api/v1/cards': {
				items: [
					card(ID_A, { title: 'Alpha', updated_at: '2026-12-01T09:58:00Z' }),
				],
			},
		})
		await render({ vue: 'tableau' })
		expect(await screen.findByText('2 min')).toBeTruthy()
		await vi.advanceTimersByTimeAsync(180_000)
		expect(await screen.findByText('5 min')).toBeTruthy()
	})

	it('filters with the search field', async () => {
		mockApi(BASE)
		await render()
		await screen.findByText('Alpha')
		await changeField(
			screen.getByRole('textbox', { name: 'Rechercher des tâches' }),
			{ target: { value: 'beta' } },
		)
		expect(screen.queryByText('Alpha')).toBeNull()
		expect(screen.getByText('Beta')).toBeTruthy()
	})

	it('applies the status, agent and project filters from the URL', async () => {
		mockApi(BASE)
		await render({ statut: 'progress' })
		expect(await screen.findByText('Alpha')).toBeTruthy()
		expect(screen.queryByText('Beta')).toBeNull()
		expect(screen.queryByText('Gamma')).toBeNull()
	})

	it('keeps the unassigned and project filters', async () => {
		mockApi(BASE)
		const { unmount } = await render({ agent: 'aucun' })
		expect(await screen.findByText('Beta')).toBeTruthy()
		expect(screen.queryByText('Alpha')).toBeNull()
		unmount()
		await render({ projet: 'p1' })
		expect(await screen.findByText('Alpha')).toBeTruthy()
		expect(screen.queryByText('Beta')).toBeNull()
	})

	it('writes the chosen filter, sort and grouping to the URL', async () => {
		mockApi(BASE)
		const { router } = await render()
		await screen.findByText('Alpha')
		await changeField(screen.getByLabelText('Agent'), {
			target: { value: 'Agent : Veille légale' },
		})
		await waitFor(() =>
			expect(router.state.location.search).toMatchObject({
				agent: AGENT_LEAD,
			}),
		)
		await changeField(screen.getByLabelText('Projet'), {
			target: { value: 'p1' },
		})
		await waitFor(() =>
			expect(router.state.location.search).toMatchObject({ projet: 'p1' }),
		)
		await changeField(screen.getByLabelText('Trier par'), {
			target: { value: 'titre' },
		})
		await waitFor(() =>
			expect(router.state.location.search).toMatchObject({ tri: 'titre' }),
		)
		await changeField(screen.getByLabelText('Grouper par'), {
			target: { value: 'agent' },
		})
		await waitFor(() =>
			expect(router.state.location.search).toMatchObject({ groupe: 'agent' }),
		)
	})

	it('groups by agent and by project', async () => {
		mockApi(BASE)
		const { unmount } = await render({ groupe: 'agent' })
		expect(
			await screen.findByRole('region', { name: 'Veille légale' }),
		).toBeTruthy()
		expect(screen.getByRole('region', { name: 'Non assignée' })).toBeTruthy()
		unmount()
		await render({ groupe: 'projet' })
		expect(
			await screen.findByRole('region', { name: 'Site vitrine' }),
		).toBeTruthy()
		expect(screen.getByRole('region', { name: 'Sans projet' })).toBeTruthy()
	})

	it('shows an idle assigned task with the status of its card', async () => {
		mockApi({
			...BASE,
			'GET /api/v1/cards': {
				items: [
					card(ID_A, {
						title: 'Alpha',
						column: 'todo',
						assignee_agent_id: AGENT_LEAD,
					}),
					card(ID_B, { title: 'Beta', column: 'done' }),
				],
			},
		})
		await render({ groupe: 'projet' })
		const icon = (title: string) =>
			screen
				.getByRole('link', { name: title })
				.closest('li')
				?.querySelector('svg')
				?.getAttribute('class')
		await screen.findByText('Alpha')
		expect(icon('Alpha')).toContain('text-signal-attention-ink')
		expect(icon('Beta')).toContain('text-signal-success')
	})

	it('sorts by title', async () => {
		mockApi(BASE)
		await render({ groupe: 'projet', tri: 'titre' })
		const region = await screen.findByRole('region', { name: 'Sans projet' })
		const text = region.textContent ?? ''
		expect(text.indexOf('Beta')).toBeLessThan(text.indexOf('Gamma'))
	})

	it('shows an empty state', async () => {
		mockApi({ ...BASE, 'GET /api/v1/cards': { items: [] } })
		await render()
		expect(await screen.findByText('Aucune tâche')).toBeTruthy()
	})

	it('shows an error when the list fails', async () => {
		mockApi({
			...BASE,
			'GET /api/v1/cards': {
				status: 500,
				body: { code: 'x', message: 'x', status: 500 },
			},
		})
		await render()
		expect(
			await screen.findByText('Impossible de charger les tâches.'),
		).toBeTruthy()
	})

	it('removes the status filter that came from the URL', async () => {
		mockApi(BASE)
		const { router } = await render({ statut: 'progress' })
		fireEvent.click(
			await screen.findByRole('button', { name: /Statut : en cours/ }),
		)
		await waitFor(() =>
			expect(router.state.location.search).not.toHaveProperty('statut'),
		)
	})

	it('validates or rejects a proposed task from its row', async () => {
		const proposed = card(ID_B, {
			title: 'Beta',
			column: 'proposed',
			version: 4,
		})
		const fetchMock = mockApi({
			...BASE,
			'GET /api/v1/cards': { items: [proposed] },
			[`POST /api/v1/cards/${ID_B}/move`]: { ...proposed, column: 'todo' },
		})
		await render()
		const group = await screen.findByRole('region', { name: 'À valider' })
		expect(
			screen.getByText('Proposées par les agents, rien ne bouge sans toi.'),
		).toBeTruthy()
		expect(screen.getByRole('button', { name: 'Rejeter : Beta' })).toBeTruthy()
		fireEvent.click(screen.getByRole('button', { name: 'Valider : Beta' }))
		expect(await screen.findByText('Tâche validée')).toBeTruthy()
		expect(jsonBody(fetchMock, 'POST', `/api/v1/cards/${ID_B}/move`)).toEqual({
			expected_version: 4,
			to: 'todo',
		})
		expect(group).toBeTruthy()
	})

	it('shows the first rows of a long group and the rest on demand', async () => {
		mockApi({
			...BASE,
			'GET /api/v1/cards': {
				items: Array.from({ length: 7 }, (_, i) =>
					card(`4444444${i}-dddd-4000-8000-00000000000${i}`, {
						title: `Tâche ${i}`,
					}),
				),
			},
		})
		await render()
		const group = await screen.findByRole('region', { name: 'À faire' })
		expect(group.querySelectorAll('li')).toHaveLength(5)
		fireEvent.click(screen.getByRole('button', { name: '2 autres' }))
		expect(group.querySelectorAll('li')).toHaveLength(7)
	})

	it('opens the new task chat page', async () => {
		mockApi(BASE)
		const { router } = await render()
		fireEvent.click(await screen.findByRole('link', { name: 'Nouvelle tâche' }))
		await waitFor(() =>
			expect(router.state.location.pathname).toBe('/tasks/nouvelle'),
		)
	})
})
