import { fireEvent, screen, waitFor, within } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import type { Schemas } from '#/api/api.client'
import { renderAtPath } from '#/components/layout/test-router'
import { TaskPage } from '#/domain/tasks/feature/task-page'
import {
	AGENT_LEAD,
	AGENTS_ROUTE,
	card,
	jsonBody,
} from '#/domain/tasks/test-fixtures'
import { clearAuth } from '#/store/auth.store'
import { mockApi, withQueryClient } from '#/test-utils/api-mock'

const EXTRA = [
	'/tasks',
	'/tasks/$taskId',
	'/agents/$agentId/{-$tab}',
	'/settings/integrations/github',
]

const ROOT = '11111111-aaaa-4000-8000-000000000001'
const RUN = '77777777-eeee-4000-8000-000000000007'
const CREATED = '44444444-dddd-4000-8000-000000000004'
const WORKSITES = '/api/v1/projects/p1/worksites'

const run = {
	id: RUN,
	status: 'succeeded',
	created_at: '2026-11-01T10:00:00.000Z',
	started_at: '2026-11-01T10:00:00.000Z',
	finished_at: '2026-11-01T10:05:00.000Z',
	initiated_by: 'user-1',
	pipeline: [],
}

const entry = (
	rank: number,
	extra: Partial<Schemas.TriageEntryResponse> = {},
): Schemas.TriageEntryResponse => ({
	issue: rank + 10,
	title: `Issue ${rank}`,
	html_url: `https://github.test/o/r/issues/${rank + 10}`,
	rank,
	reason: `Raison ${rank}`,
	size: 'M',
	depends_on: [],
	questions: [],
	...extra,
})

const timeline = (execution: Schemas.ExecutionResponse | null) => ({
	decisions: [],
	run: { ...run, repository: 'acme/site' },
	steps: [
		{
			cost_micros: 0,
			input_tokens: 0,
			output_tokens: 0,
			kind: 'execute',
			seq: 1,
			started_at: run.created_at,
			status: 'succeeded',
			tool_calls: [],
			execution,
		},
	],
	totals: { cost_micros: 0, input_tokens: 0, output_tokens: 0 },
})

const plan = {
	id: 'ap-7',
	kind: 'repository_change',
	title: 'Plan',
	detail: {
		repository: 'acme/site',
		base_branch: 'main',
		plan: '- Faire',
		truncated: false,
	},
	requested_by_agent_id: AGENT_LEAD,
	card_id: ROOT,
	run_id: RUN,
	status: 'pending',
	decided_by: null,
	decided_at: null,
	decision_note: null,
	created_at: '2026-11-01T10:05:00.000Z',
	resumed_run_id: null,
}

const TRIAGE: Schemas.TriageResponse = {
	entries: [
		entry(1, { size: 'S' }),
		entry(2, {
			size: 'L',
			depends_on: [7, 9],
			questions: ['Quelle base ?'],
		}),
		entry(3),
	],
	refused: ['La ligne de #99 cite une issue absente.'],
}

const routes = (
	execution: Schemas.ExecutionResponse | null,
	options: {
		project?: boolean
		plan?: boolean
		extra?: Record<string, unknown>
	} = {},
) => ({
	...AGENTS_ROUTE,
	[`GET /api/v1/cards/${ROOT}`]: {
		card: card(ROOT, {
			title: 'Audit',
			assignee_agent_id: AGENT_LEAD,
			repositories: ['acme/other'],
			...(options.project === false
				? {}
				: { project: { id: 'p1', name: 'Site vitrine' } }),
		}),
		comments: [],
		runs: [run],
	},
	'GET /api/v1/cards': { items: [] },
	[`GET /api/v1/runs/${RUN}/timeline`]: timeline(execution),
	'GET /api/v1/approvals': {
		items: options.plan ? [plan] : [],
		pending: options.plan ? 1 : 0,
	},
	...options.extra,
})

const open = () =>
	renderAtPath(
		withQueryClient(<TaskPage pathId={ROOT} />),
		`/tasks/${ROOT}`,
		EXTRA,
	)

afterEach(() => {
	vi.unstubAllGlobals()
	clearAuth()
})

const launchButton = (region: HTMLElement, index: number) =>
	within(region).getAllByRole('button', {
		name: 'Lancer le chantier',
	})[index] as HTMLElement

const panel = () => screen.findByRole('region', { name: 'Tri des issues' })

describe('issue triage panel', () => {
	it('lists the rows in rank order with their details', async () => {
		mockApi(routes({ triage: TRIAGE }))
		await open()
		const region = await panel()
		const rows = within(region).getAllByRole('listitem')
		const items = rows.filter((row) => row.textContent?.includes('Raison'))
		expect(items).toHaveLength(3)
		expect(items[0]?.textContent).toContain('#11 Issue 1')
		expect(items[1]?.textContent).toContain('#12 Issue 2')
		expect(items[1]?.textContent).toContain('L')
		expect(items[1]?.textContent).toContain('Raison 2')
		expect(items[1]?.textContent).toContain('Dépend de #7, #9')
		expect(items[1]?.textContent).toContain('Questions ouvertes')
		expect(items[1]?.textContent).toContain('Quelle base ?')
		expect(items[0]?.textContent).not.toContain('Dépend de')
		expect(items[0]?.textContent).not.toContain('Questions ouvertes')
		const link = within(region).getByRole('link', { name: /#11 Issue 1/ })
		expect(link.getAttribute('href')).toBe('https://github.test/o/r/issues/11')
		expect(link.getAttribute('target')).toBe('_blank')
		expect(link.getAttribute('rel')).toBe('noreferrer')
	})

	it('lists refused lines', async () => {
		mockApi(routes({ triage: TRIAGE }))
		await open()
		const region = await panel()
		expect(within(region).getByText('Lignes refusées')).toBeTruthy()
		expect(
			within(region).getByText('La ligne de #99 cite une issue absente.'),
		).toBeTruthy()
	})

	it('shows Plan proposé instead of the button on rank 1 when a plan exists', async () => {
		mockApi(routes({ triage: TRIAGE }, { plan: true }))
		await open()
		const region = await panel()
		await waitFor(() =>
			expect(within(region).getByText('Plan proposé')).toBeTruthy(),
		)
		expect(
			within(region).getAllByRole('button', { name: 'Lancer le chantier' }),
		).toHaveLength(2)
	})

	it('gives rank 1 the button when no plan exists', async () => {
		mockApi(routes({ triage: TRIAGE }))
		await open()
		const region = await panel()
		expect(within(region).queryByText('Plan proposé')).toBeNull()
		expect(
			within(region).getAllByRole('button', { name: 'Lancer le chantier' }),
		).toHaveLength(3)
	})

	it('launches exactly one worksite on click and links to the task', async () => {
		const fetchMock = mockApi(
			routes(
				{ triage: TRIAGE },
				{
					extra: {
						[`POST ${WORKSITES}`]: {
							worksites: [{ card: card(CREATED), run_id: 'r2' }],
						},
					},
				},
			),
		)
		await open()
		const region = await panel()
		expect(jsonBody(fetchMock, 'POST', WORKSITES)).toBeUndefined()
		fireEvent.click(launchButton(region, 1))
		expect(await within(region).findByText(/Chantier lancé/)).toBeTruthy()
		expect(
			fetchMock.mock.calls.filter(
				([, init]) => (init as RequestInit | undefined)?.method === 'POST',
			),
		).toHaveLength(1)
		expect(jsonBody(fetchMock, 'POST', WORKSITES)).toEqual({
			repository: 'acme/site',
			prompts: [],
			issues: [12],
		})
		expect(
			within(region)
				.getByRole('link', { name: 'Ouvrir la tâche' })
				.getAttribute('href'),
		).toBe(`/tasks/${CREATED}`)
	})

	it('shows the already-imported message on a 409', async () => {
		mockApi(
			routes(
				{ triage: TRIAGE },
				{
					extra: {
						[`POST ${WORKSITES}`]: {
							status: 409,
							body: {
								code: 'issue_already_imported',
								message: 'issue_already_imported',
								status: 409,
							},
						},
					},
				},
			),
		)
		await open()
		const region = await panel()
		fireEvent.click(launchButton(region, 0))
		expect(
			await within(region).findByText('Cette issue a déjà un chantier.'),
		).toBeTruthy()
	})

	it('disables the button without a project and says why', async () => {
		mockApi(routes({ triage: TRIAGE }, { project: false }))
		await open()
		const region = await panel()
		for (const button of within(region).getAllByRole('button', {
			name: 'Lancer le chantier',
		})) {
			expect((button as HTMLButtonElement).disabled).toBe(true)
		}
		expect(
			within(region).getAllByText(
				'Aucun projet : rattache la tâche à un projet pour lancer un chantier.',
			),
		).toHaveLength(3)
	})

	it('shows no panel without a triage', async () => {
		mockApi(routes({ triage: null }))
		await open()
		await screen.findByRole('heading', { level: 1 })
		await waitFor(() => expect(screen.queryByText('Tri des issues')).toBeNull())
	})
})

describe('issue context banner', () => {
	it('points to the GitHub integrations when the permission is missing', async () => {
		mockApi(
			routes({
				issue_context: { status: 'unavailable', reason: 'missing_permission' },
			}),
		)
		await open()
		expect(
			await screen.findByText(/l'application GitHub n'a pas la permission/),
		).toBeTruthy()
		expect(
			screen
				.getByRole('link', { name: 'Ouvrir les intégrations GitHub' })
				.getAttribute('href'),
		).toBe('/settings/integrations/github')
	})

	it('asks to relaunch when GitHub did not answer', async () => {
		mockApi(
			routes({
				issue_context: { status: 'unavailable', reason: 'unreachable' },
			}),
		)
		await open()
		expect(
			await screen.findByText(
				"Les issues GitHub n'ont pas été lues : GitHub n'a pas répondu. Relance l'agent.",
			),
		).toBeTruthy()
	})

	it('shows nothing when the context is available', async () => {
		mockApi(
			routes({
				issue_context: { status: 'available', issues: [], left_out: 0 },
			}),
		)
		await open()
		await screen.findByRole('heading', { level: 1 })
		await waitFor(() =>
			expect(
				screen.queryByText(/Les issues GitHub n'ont pas été lues/),
			).toBeNull(),
		)
	})
})
