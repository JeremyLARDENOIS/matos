import { act, fireEvent, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { Schemas } from '#/api/api.client'
import { renderAtPath } from '#/components/layout/test-router'
import { TaskPage } from '#/domain/tasks/feature/task-page'
import { cancellingStore } from '#/domain/tasks/hooks/use-cancel-run'
import {
	AGENT_LEAD,
	AGENT_SUB,
	AGENTS_ROUTE,
	agent,
	card,
	jsonBody,
} from '#/domain/tasks/test-fixtures'
import { type RunSubscriptionHandlers, realtimeStore } from '#/lib/realtime'
import { clearAuth } from '#/store/auth.store'
import { mockApi, withQueryClient } from '#/test-utils/api-mock'
import { HARNESS_ROUTES } from '#/test-utils/harnesses'
import { changeField, pickOption } from '#/test-utils/select'

const realtime = vi.hoisted(() => ({
	handlers: null as RunSubscriptionHandlers | null,
}))

vi.mock('#/lib/realtime', async (importOriginal) => ({
	...(await importOriginal<typeof import('#/lib/realtime')>()),
	subscribeRun: (_runId: string, handlers: RunSubscriptionHandlers) => {
		realtime.handlers = handlers
		return () => {
			realtime.handlers = null
		}
	},
}))

const EXTRA = ['/tasks', '/tasks/$taskId', '/agents/$agentId/{-$tab}']

const ROOT = '11111111-aaaa-4000-8000-000000000001'
const KID_DONE = '22222222-bbbb-4000-8000-000000000002'
const KID_OPEN = '33333333-cccc-4000-8000-000000000003'

const root = card(ROOT, {
	title: 'Tâche racine',
	description: 'Contexte détaillé',
	column: 'todo',
	assignee_agent_id: AGENT_LEAD,
	project: { id: 'p1', name: 'Site vitrine' },
	client: { id: 'c1', name: 'Acme' },
	labels: ['routine'],
	priority: 'high',
	version: 7,
})

const list = (items: ReturnType<typeof card>[]) => ({ items })

const BASE = {
	...AGENTS_ROUTE,
	[`GET /api/v1/cards/${ROOT}`]: {
		card: root,
		comments: [
			{
				id: 'cm1',
				author_subject: 'user-1',
				author_actor: 'Nathaël',
				body: 'Premier commentaire',
				created_at: new Date().toISOString(),
			},
		],
		runs: [],
	},
	'GET /api/v1/cards': list([
		root,
		card(KID_DONE, { title: 'Fille faite', column: 'done', parent_id: ROOT }),
		card(KID_OPEN, { title: 'Fille ouverte', parent_id: ROOT }),
	]),
}

beforeEach(() => {
	URL.createObjectURL = vi.fn(() => 'blob:preview')
	URL.revokeObjectURL = vi.fn()
})

afterEach(() => {
	realtimeStore.setState(() => ({ state: 'offline' }))
	cancellingStore.setState(() => ({ runIds: [] }))
	vi.unstubAllGlobals()
	clearAuth()
})

const open = (pathId: string) =>
	renderAtPath(
		withQueryClient(<TaskPage pathId={pathId} />),
		`/tasks/${pathId}`,
		EXTRA,
	)

describe('TaskPage', () => {
	describe('model of the task', () => {
		const GENERALIST = 'a0000000-0000-4000-8000-0000000000ff'
		const route = (extra: Partial<Schemas.CardResponse>) => {
			const shown = { ...root, ...extra }
			return mockApi({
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
				[`GET /api/v1/cards/${ROOT}`]: { card: shown, comments: [], runs: [] },
				'GET /api/v1/cards': list([shown]),
				[`PATCH /api/v1/cards/${ROOT}`]: shown,
			})
		}
		const pick = async (model: string | RegExp) => {
			const user = userEvent.setup()
			await user.click(await screen.findByRole('button', { name: /^Agent : / }))
			await user.click(
				await screen.findByRole('menuitem', { name: /Généraliste/ }),
			)
			fireEvent.click(await screen.findByRole('menuitemradio', { name: model }))
		}
		const patched = (fetchMock: ReturnType<typeof mockApi>) =>
			waitFor(() => {
				const body = jsonBody(fetchMock, 'PATCH', `/api/v1/cards/${ROOT}`)
				expect(body).toBeDefined()
				return body
			})

		it('hands the task to the Généraliste with the chosen model', async () => {
			const fetchMock = route({})
			await open(ROOT)
			await pick('gpt-6-sol')
			expect(await patched(fetchMock)).toEqual({
				assignee_agent_id: GENERALIST,
				model: 'gpt-6-sol',
				expected_version: 7,
			})
		})

		it('shows the model of the task and goes back to the own one with Auto', async () => {
			const fetchMock = route({
				assignee_agent_id: GENERALIST,
				model: 'gpt-6-sol',
			})
			await open(ROOT)
			expect((await screen.findAllByText('gpt-6-sol')).length).toBeGreaterThan(
				0,
			)
			await pick(/^Auto/)
			expect(await patched(fetchMock)).toEqual({
				model: null,
				expected_version: 7,
			})
		})
	})

	describe('repositories', () => {
		const GITHUB = {
			'GET /api/v1/integrations/github': {
				app: null,
				installation: { account_login: 'acme' },
			},
			'GET /api/v1/integrations/github/repositories': {
				repositories: ['web', 'api'].map((name) => ({
					full_name: `acme/${name}`,
					html_url: '',
					name,
					owner: 'acme',
					private: false,
				})),
			},
		}
		const openMenu = async () => {
			const user = userEvent.setup()
			await user.click(
				await screen.findByRole('button', {
					name: 'Ajouter un fichier, un projet ou des dépôts',
				}),
			)
			await user.click(await screen.findByRole('menuitem', { name: /Dépôts/ }))
		}

		it('opens any repository of the installation for this task', async () => {
			const fetchMock = mockApi({
				...BASE,
				...GITHUB,
				[`PATCH /api/v1/cards/${ROOT}`]: root,
			})
			await open(ROOT)
			await openMenu()
			fireEvent.click(
				await screen.findByRole('menuitemcheckbox', { name: 'acme/web' }),
			)
			await waitFor(() =>
				expect(jsonBody(fetchMock, 'PATCH', `/api/v1/cards/${ROOT}`)).toEqual({
					repositories: ['acme/web'],
					expected_version: 7,
				}),
			)
		})

		it('keeps a subtask made by an agent on what it was handed', async () => {
			mockApi({
				...BASE,
				...GITHUB,
				[`GET /api/v1/cards/${ROOT}`]: {
					card: {
						...root,
						created_by_agent: 'agent:lead',
						repositories: ['acme/api'],
					},
					comments: [],
					runs: [],
				},
			})
			await open(ROOT)
			await openMenu()
			expect(
				await screen.findByText(/^Sous-tâche créée par un agent/),
			).toBeTruthy()
			expect(
				screen.getAllByRole('menuitemcheckbox').map((item) => item.textContent),
			).toEqual(['acme/api'])
		})
	})

	it('shows the plan waiting on the task and applies it', async () => {
		const plan = {
			id: 'ap-7',
			kind: 'repository_change',
			title: 'Plan de Lead à appliquer sur Hypolia/lobby',
			detail: {
				repository: 'Hypolia/lobby',
				base_branch: 'main',
				plan: '- Retirer Pitchout du menu',
				truncated: false,
			},
			requested_by_agent_id: AGENT_LEAD,
			card_id: ROOT,
			run_id: 'run-1',
			status: 'pending',
			on_approve: 'apply_plan',
			expires_at: new Date(Date.now() + 3_600_000).toISOString(),
			decided_by: null,
			decided_at: null,
			decision_note: null,
			created_at: new Date().toISOString(),
			resumed_run_id: null,
		}
		const fetchMock = mockApi({
			...BASE,
			'GET /api/v1/approvals': {
				items: [plan, { ...plan, id: 'ap-8', card_id: KID_OPEN }],
				pending: 2,
			},
			'POST /api/v1/approvals/ap-7/decide': {
				...plan,
				status: 'approved',
				resumed_run_id: 'run-2',
				resume_error: null,
			},
		})
		await open(ROOT)
		const panel = await screen.findByRole('region', {
			name: 'Décisions demandées',
		})
		expect(within(panel).getAllByRole('article')).toHaveLength(1)
		expect(within(panel).getByText('Ton accord est demandé')).toBeTruthy()
		expect(within(panel).getByText('Retirer Pitchout du menu')).toBeTruthy()
		expect(within(panel).getByText(/Autoriser applique le plan/)).toBeTruthy()
		const details = screen.getByRole('complementary', {
			name: 'Détails de la tâche',
		})
		expect(
			within(details).getByText('Une décision attend ton accord'),
		).toBeTruthy()
		fireEvent.click(
			within(panel).getByRole('button', { name: `Autoriser : ${plan.title}` }),
		)
		expect(await within(panel).findByText(/Plan appliqué/)).toBeTruthy()
		expect(
			fetchMock.mock.calls.some(
				([url, init]) =>
					String(url).endsWith('/api/v1/approvals/ap-7/decide') &&
					init?.method === 'POST',
			),
		).toBe(true)
	})

	it('renders the card, its comments and properties', async () => {
		mockApi(BASE)
		await open(ROOT)
		expect((await screen.findByRole('heading', { level: 1 })).textContent).toBe(
			'Tâche racine',
		)
		expect(screen.getAllByText('11111111').length).toBeGreaterThan(0)
		expect(screen.getAllByText('Contexte détaillé').length).toBeGreaterThan(0)
		expect(screen.getByText('Premier commentaire')).toBeTruthy()
		expect(screen.getByText('Nathaël')).toBeTruthy()
		expect(screen.getByText('À faire')).toBeTruthy()
		expect(
			screen.getByRole('link', { name: 'Tâches' }).getAttribute('href'),
		).toContain('/tasks')
		const props = screen.getByRole('complementary', {
			name: 'Détails de la tâche',
		})
		expect(within(props).getByText('Veille légale')).toBeTruthy()
		expect(within(props).getByText('Haute')).toBeTruthy()
		expect(within(props).getByText('Site vitrine')).toBeTruthy()
		expect(within(props).getByText('Acme')).toBeTruthy()
		expect(within(props).getByText('routine')).toBeTruthy()
		expect(within(props).getByText('Créée')).toBeTruthy()
		expect(within(props).getByText('Aucun dépôt accessible')).toBeTruthy()
		expect(
			within(props).getByRole('link', { name: "Voir dans le journal d'audit" }),
		).toBeTruthy()
	})

	it('shows the parent banner for a sub-task', async () => {
		mockApi({
			...BASE,
			[`GET /api/v1/cards/${KID_OPEN}`]: {
				card: card(KID_OPEN, { parent_id: ROOT, title: 'Fille ouverte' }),
				comments: [],
				runs: [],
			},
		})
		await open(KID_OPEN)
		expect(await screen.findByText(/Déléguée par/)).toBeTruthy()
		expect(
			screen
				.getAllByRole('link', { name: '11111111' })[0]
				?.getAttribute('href'),
		).toBe(`/tasks/${ROOT}`)
	})

	it('shows not found for a missing card', async () => {
		mockApi({ ...AGENTS_ROUTE, 'GET /api/v1/cards': list([]) })
		await open('99999999-0000-4000-8000-000000000009')
		expect(await screen.findByText('Tâche introuvable')).toBeTruthy()
		expect(screen.getByRole('link', { name: 'Retour aux tâches' })).toBeTruthy()
	})

	it('shows an error on a server failure', async () => {
		mockApi({
			...BASE,
			[`GET /api/v1/cards/${ROOT}`]: {
				status: 500,
				body: { code: 'x', message: 'x', status: 500 },
			},
		})
		await open(ROOT)
		expect(
			await screen.findByText('Impossible de charger la tâche.'),
		).toBeTruthy()
	})

	it('changes the assignee through the card update', async () => {
		const fetchMock = mockApi({
			...BASE,
			[`PATCH /api/v1/cards/${ROOT}`]: {
				...root,
				assignee_agent_id: AGENT_SUB,
				version: 8,
			},
		})
		await open(ROOT)
		const user = userEvent.setup()
		await user.click(await screen.findByRole('button', { name: /^Agent/ }))
		await user.click(
			await screen.findByRole('menuitemradio', { name: /Registre/ }),
		)
		await waitFor(() =>
			expect(jsonBody(fetchMock, 'PATCH', `/api/v1/cards/${ROOT}`)).toEqual({
				assignee_agent_id: AGENT_SUB,
				expected_version: 7,
			}),
		)
		expect(await screen.findByText('Assignée à Registre')).toBeTruthy()
		await waitFor(() =>
			expect(
				fetchMock.mock.calls.filter(
					([input]) =>
						new URL(String(input)).pathname === `/api/v1/cards/${ROOT}`,
				).length,
			).toBeGreaterThan(2),
		)
	})

	it('saves one edited field with the card version', async () => {
		const fetchMock = mockApi({
			...BASE,
			'GET /api/v1/members': { items: [] },
			'GET /api/v1/clients': { items: [] },
			[`PATCH /api/v1/cards/${ROOT}`]: {
				...root,
				priority: 'urgent',
				version: 8,
			},
		})
		await open(ROOT)
		await pickOption(await screen.findByLabelText('Priorité'), 'urgent')
		await waitFor(() =>
			expect(jsonBody(fetchMock, 'PATCH', `/api/v1/cards/${ROOT}`)).toEqual({
				priority: 'urgent',
				expected_version: 7,
			}),
		)
	})

	it('shows the conflict message and restores the server value on a 409', async () => {
		mockApi({
			...BASE,
			'GET /api/v1/members': { items: [] },
			'GET /api/v1/clients': { items: [] },
			[`PATCH /api/v1/cards/${ROOT}`]: {
				status: 409,
				body: { code: 'version_conflict', message: 'stale', status: 409 },
			},
		})
		await open(ROOT)
		const priority = await screen.findByLabelText('Priorité')
		await pickOption(priority, 'low')
		expect(
			await screen.findByText('Cette tâche a changé entre-temps, réessaie'),
		).toBeTruthy()
		await waitFor(() =>
			expect(screen.getByLabelText('Priorité').getAttribute('data-value')).toBe(
				'high',
			),
		)
	})

	it('posts a comment through the API', async () => {
		const fetchMock = mockApi({
			...BASE,
			[`POST /api/v1/cards/${ROOT}/comments`]: {
				status: 201,
				body: {
					id: 'cm2',
					author_subject: 'user-1',
					body: 'Bonjour',
					created_at: new Date().toISOString(),
				},
			},
		})
		await open(ROOT)
		const field = await screen.findByRole('textbox', { name: 'Message' })
		await changeField(field, { target: { value: 'Bonjour' } })
		fireEvent.click(screen.getByRole('button', { name: 'Envoyer' }))
		await waitFor(() =>
			expect(
				jsonBody(fetchMock, 'POST', `/api/v1/cards/${ROOT}/comments`),
			).toEqual({ body: 'Bonjour' }),
		)
		await waitFor(() => expect((field as HTMLTextAreaElement).value).toBe(''))
	})

	it('a reply starts the agent and shows it working', async () => {
		const RUN = '99999999-eeee-4000-8000-000000000009'
		mockApi({
			...BASE,
			[`POST /api/v1/cards/${ROOT}/comments`]: {
				status: 201,
				body: {
					id: 'cm2',
					author_subject: 'user-1',
					body: 'Ajoute les montants',
					created_at: new Date().toISOString(),
					agent_run: { run_id: RUN },
				},
			},
			[`GET /api/v1/runs/${RUN}`]: {
				id: RUN,
				status: 'running',
				created_at: new Date().toISOString(),
				initiated_by: 'user-1',
				pipeline: [],
			},
			[`GET /api/v1/runs/${RUN}/events`]: {
				events: [
					{
						seq: 1,
						kind: 'tool_use',
						payload: { id: 't1', tool: 'mestier__list_projects', input: {} },
						created_at: new Date().toISOString(),
					},
				],
				next_after: null,
			},
		})
		await open(ROOT)
		const field = await screen.findByRole('textbox', { name: 'Message' })
		expect((field as HTMLTextAreaElement).placeholder).toMatch(/^Répondre à/)
		await changeField(field, { target: { value: 'Ajoute les montants' } })
		fireEvent.click(screen.getByRole('button', { name: 'Envoyer' }))
		const panel = await screen.findByRole('region', {
			name: "Exécution de l'agent",
		})
		expect(await within(panel).findByText('En cours')).toBeTruthy()
		expect(within(panel).getByText('écrit…')).toBeTruthy()
		expect(
			await within(panel).findByText(/mestier__list_projects/),
		).toBeTruthy()
	})

	it('says the agent is busy when a reply lands during a run', async () => {
		mockApi({
			...BASE,
			[`POST /api/v1/cards/${ROOT}/comments`]: {
				status: 201,
				body: {
					id: 'cm2',
					author_subject: 'user-1',
					body: 'Et aussi',
					created_at: new Date().toISOString(),
					agent_run: {
						skipped: 'agent_busy',
						message: "L'agent travaille déjà sur cette tâche.",
					},
				},
			},
		})
		await open(ROOT)
		await changeField(await screen.findByRole('textbox', { name: 'Message' }), {
			target: { value: 'Et aussi' },
		})
		fireEvent.click(screen.getByRole('button', { name: 'Envoyer' }))
		expect(
			await screen.findByText(
				"Message en file : l'agent le lira à la fin de son tour.",
			),
		).toBeTruthy()
	})
})

const LIVE_RUN = '77777777-eeee-4000-8000-000000000007'
const STARTED = '2026-11-01T10:00:00.000Z'
const BEFORE = '2026-11-01T09:00:00.000Z'
const AFTER = '2026-11-01T10:05:00.000Z'

const runRow = (status: string, extra: Record<string, unknown> = {}) => ({
	id: LIVE_RUN,
	status,
	created_at: STARTED,
	started_at: STARTED,
	initiated_by: 'user-1',
	pipeline: [],
	...extra,
})

const humanComment = (id: string, body: string, at: string) => ({
	id,
	author_subject: 'user-1',
	author_actor: 'Nathaël',
	body,
	created_at: at,
})

const eventRow = (
	seq: number,
	kind: string,
	payload: Record<string, unknown>,
) => ({ seq, kind, payload, created_at: STARTED })

const working = (
	comments: unknown[] = [],
	extra: Record<string, unknown> = {},
) => ({
	...BASE,
	[`GET /api/v1/cards/${ROOT}`]: {
		card: root,
		comments,
		runs: [runRow('running')],
	},
	[`GET /api/v1/runs/${LIVE_RUN}`]: runRow('running'),
	[`GET /api/v1/runs/${LIVE_RUN}/events`]: {
		events: [
			eventRow(1, 'assistant_text', { text: 'Je commence', truncated: false }),
			eventRow(2, 'tool_use', { id: 't1', tool: 'lire', input: { p: 'a' } }),
			eventRow(3, 'tool_result', { id: 't1', succeeded: true, output: 'ok' }),
		],
		next_after: null,
	},
	[`POST /api/v1/runs/${LIVE_RUN}/cancel`]: {
		already_cancelled: false,
		status: 'cancelled',
	},
	...extra,
})

const posted = (id: string, body: string, agentRun?: unknown) => ({
	status: 201,
	body: {
		id,
		author_subject: 'user-1',
		body,
		created_at: new Date().toISOString(),
		...(agentRun ? { agent_run: agentRun } : {}),
	},
})

const callsTo = (
	fetchMock: ReturnType<typeof mockApi>,
	method: string,
	path: string,
) =>
	fetchMock.mock.calls.filter(
		([input, init]) =>
			new URL(String(input)).pathname === path &&
			(init?.method ?? 'GET') === method,
	)

describe('TaskPage live thread', () => {
	it('shows the stream of a working run, its live text and no polling when realtime is up', async () => {
		realtimeStore.setState(() => ({ state: 'connected' }))
		mockApi(working())
		await open(ROOT)
		const turn = await screen.findByRole('region', {
			name: "Exécution de l'agent",
		})
		expect(await within(turn).findByText('Je commence')).toBeTruthy()
		expect(within(turn).getByRole('button', { name: /lire/ })).toBeTruthy()
		await waitFor(() => expect(realtime.handlers).not.toBeNull())
		act(() => {
			realtime.handlers?.onSubscribed()
			realtime.handlers?.onDelta(3, 'texte en train de venir')
		})
		expect(
			await within(turn).findByText('texte en train de venir'),
		).toBeTruthy()
		expect(turn.getAttribute('aria-busy')).toBe('true')
	})

	it('offers to go back down when the reader scrolled up during a run', async () => {
		mockApi(working())
		await open(ROOT)
		const turn = await screen.findByRole('region', {
			name: "Exécution de l'agent",
		})
		const scroller = turn.closest('.overflow-auto') as HTMLElement
		expect(screen.queryByRole('button', { name: 'Aller en bas' })).toBeNull()
		for (const [key, value] of Object.entries({
			scrollHeight: 2000,
			clientHeight: 500,
			scrollTop: 100,
		})) {
			Object.defineProperty(scroller, key, {
				configurable: true,
				writable: true,
				value,
			})
		}
		act(() => {
			fireEvent.scroll(scroller)
		})
		fireEvent.click(await screen.findByRole('button', { name: 'Aller en bas' }))
		await waitFor(() => expect(scroller.scrollTop).toBe(2000))
	})

	it('stops the run from the turn or the composer', async () => {
		const fetchMock = mockApi(working())
		await open(ROOT)
		await screen.findByRole('region', { name: "Exécution de l'agent" })
		const stops = await screen.findAllByRole('button', { name: 'Arrêter' })
		expect(stops).toHaveLength(2)
		fireEvent.click(stops[1])
		await waitFor(() =>
			expect(
				callsTo(fetchMock, 'POST', `/api/v1/runs/${LIVE_RUN}/cancel`),
			).toHaveLength(1),
		)
		fireEvent.click(screen.getAllByRole('button', { name: 'Arrêter' })[0])
		await waitFor(() =>
			expect(
				callsTo(fetchMock, 'POST', `/api/v1/runs/${LIVE_RUN}/cancel`),
			).toHaveLength(2),
		)
	})

	it('stops with the keyboard shortcut', async () => {
		const fetchMock = mockApi(working())
		await open(ROOT)
		await screen.findAllByRole('button', { name: 'Arrêter' })
		fireEvent.keyDown(window, { key: '.', metaKey: true })
		await waitFor(() =>
			expect(
				callsTo(fetchMock, 'POST', `/api/v1/runs/${LIVE_RUN}/cancel`),
			).toHaveLength(1),
		)
	})

	it('shows the cancelling state', async () => {
		mockApi(working())
		cancellingStore.setState(() => ({ runIds: [LIVE_RUN] }))
		await open(ROOT)
		const buttons = await screen.findAllByRole('button', {
			name: 'Arrêt en cours…',
		})
		expect(buttons).toHaveLength(2)
		for (const button of buttons) {
			expect((button as HTMLButtonElement).disabled).toBe(true)
		}
		expect(screen.getAllByText('Arrêt en cours…').length).toBeGreaterThan(0)
	})

	it('keeps a refusal to stop on screen', async () => {
		mockApi(
			working([], {
				[`POST /api/v1/runs/${LIVE_RUN}/cancel`]: {
					status: 403,
					body: { code: 'cancel_forbidden', message: 'non', status: 403 },
				},
			}),
		)
		await open(ROOT)
		fireEvent.click(
			(await screen.findAllByRole('button', { name: 'Arrêter' }))[0],
		)
		const alert = await screen.findByRole('alert')
		expect(alert.textContent).toContain(
			"Seule la personne qui a lancé le run ou un admin peut l'arrêter.",
		)
	})

	it('refreshes without a message when the run already finished', async () => {
		const fetchMock = mockApi(
			working([], {
				[`POST /api/v1/runs/${LIVE_RUN}/cancel`]: {
					status: 409,
					body: { code: 'run_already_finished', message: 'fini', status: 409 },
				},
			}),
		)
		await open(ROOT)
		await screen.findByRole('region', { name: "Exécution de l'agent" })
		const before = callsTo(fetchMock, 'GET', `/api/v1/runs/${LIVE_RUN}`).length
		fireEvent.click(
			(await screen.findAllByRole('button', { name: 'Arrêter' }))[0],
		)
		await waitFor(() =>
			expect(
				callsTo(fetchMock, 'GET', `/api/v1/runs/${LIVE_RUN}`).length,
			).toBeGreaterThan(before),
		)
		expect(screen.queryByRole('alert')).toBeNull()
	})

	it('queues a message while the run works and sends with interrupt on demand', async () => {
		const fetchMock = mockApi(
			working([], {
				[`POST /api/v1/cards/${ROOT}/comments`]: posted('cm9', 'Suite', {
					skipped: 'agent_busy',
				}),
			}),
		)
		await open(ROOT)
		const field = await screen.findByRole('textbox', { name: 'Message' })
		await screen.findAllByRole('button', { name: 'Arrêter' })
		expect(
			screen.queryByRole('button', { name: 'Arrêter et envoyer' }),
		).toBeNull()
		await changeField(field, { target: { value: 'Suite' } })
		const both = screen.getByRole('button', { name: 'Arrêter et envoyer' })
		expect(both.getAttribute('aria-keyshortcuts')).toBe(
			'Control+Shift+Enter Meta+Shift+Enter',
		)
		fireEvent.click(screen.getByRole('button', { name: 'Envoyer' }))
		await waitFor(() =>
			expect(
				jsonBody(fetchMock, 'POST', `/api/v1/cards/${ROOT}/comments`),
			).toEqual({ body: 'Suite' }),
		)
		expect(
			await screen.findByText(
				"Message en file : l'agent le lira à la fin de son tour.",
			),
		).toBeTruthy()
	})

	it('sends with interrupt from the button and adopts the new run', async () => {
		const NEXT = '88888888-eeee-4000-8000-000000000008'
		const fetchMock = mockApi(
			working([], {
				[`POST /api/v1/cards/${ROOT}/comments`]: posted('cm9', 'Change', {
					run_id: NEXT,
				}),
				[`GET /api/v1/runs/${NEXT}`]: runRow('running', { id: NEXT }),
			}),
		)
		await open(ROOT)
		const field = await screen.findByRole('textbox', { name: 'Message' })
		await changeField(field, { target: { value: 'Change' } })
		fireEvent.click(
			await screen.findByRole('button', { name: 'Arrêter et envoyer' }),
		)
		await waitFor(() =>
			expect(
				jsonBody(fetchMock, 'POST', `/api/v1/cards/${ROOT}/comments`),
			).toEqual({ body: 'Change', interrupt: true }),
		)
		await waitFor(() =>
			expect(
				callsTo(fetchMock, 'GET', `/api/v1/runs/${NEXT}`).length,
			).toBeGreaterThan(0),
		)
	})

	it('wires the send shortcuts', async () => {
		const fetchMock = mockApi(
			working([], {
				[`POST /api/v1/cards/${ROOT}/comments`]: posted('cm9', 'x'),
			}),
		)
		await open(ROOT)
		const field = await screen.findByRole('textbox', { name: 'Message' })
		await screen.findAllByRole('button', { name: 'Arrêter' })
		await changeField(field, { target: { value: 'un' } })
		fireEvent.keyDown(field, { key: 'Enter', metaKey: true })
		await waitFor(() =>
			expect(
				callsTo(fetchMock, 'POST', `/api/v1/cards/${ROOT}/comments`),
			).toHaveLength(1),
		)
		await changeField(field, { target: { value: 'deux' } })
		fireEvent.keyDown(field, { key: 'Enter', metaKey: true, shiftKey: true })
		await waitFor(() =>
			expect(
				callsTo(fetchMock, 'POST', `/api/v1/cards/${ROOT}/comments`),
			).toHaveLength(2),
		)
		const bodies = callsTo(
			fetchMock,
			'POST',
			`/api/v1/cards/${ROOT}/comments`,
		).map(([, init]) => JSON.parse(String(init?.body)))
		expect(bodies).toEqual([{ body: 'un' }, { body: 'deux', interrupt: true }])
	})

	it('does nothing special on Escape in an empty composer', async () => {
		const fetchMock = mockApi(working())
		await open(ROOT)
		const field = await screen.findByRole('textbox', { name: 'Message' })
		fireEvent.keyDown(field, { key: 'Escape' })
		expect(
			callsTo(fetchMock, 'POST', `/api/v1/runs/${LIVE_RUN}/cancel`),
		).toHaveLength(0)
	})

	const failingSend = async () => {
		const fetchMock = mockApi({
			...BASE,
			[`POST /api/v1/cards/${ROOT}/comments`]: {
				status: 500,
				body: { code: 'boom', message: 'boom', status: 500 },
			},
		})
		await open(ROOT)
		const field = await screen.findByRole('textbox', { name: 'Message' })
		await changeField(field, { target: { value: 'Perdu' } })
		fireEvent.click(screen.getByRole('button', { name: 'Envoyer' }))
		expect(await screen.findByText('Non envoyé')).toBeTruthy()
		expect(screen.getByText('Perdu')).toBeTruthy()
		return fetchMock
	}

	it('marks a failed message and lets one retry it', async () => {
		const fetchMock = await failingSend()
		fireEvent.click(screen.getByRole('button', { name: 'Réessayer' }))
		await waitFor(() =>
			expect(
				callsTo(fetchMock, 'POST', `/api/v1/cards/${ROOT}/comments`),
			).toHaveLength(2),
		)
	})

	it('lets one discard a failed message', async () => {
		await failingSend()
		fireEvent.click(screen.getByRole('button', { name: 'Supprimer' }))
		await waitFor(() => expect(screen.queryByText('Perdu')).toBeNull())
		expect(screen.queryByText('Non envoyé')).toBeNull()
	})

	it('marks only the messages written after the run started as queued', async () => {
		mockApi(
			working([
				humanComment('old', 'Avant le run', BEFORE),
				humanComment('new', 'Pendant le run', AFTER),
			]),
		)
		await open(ROOT)
		await screen.findByText('Pendant le run')
		expect(
			screen.getAllByText("En file : l'agent le lira à la fin de son tour"),
		).toHaveLength(1)
	})

	it('shows one fold above the final comment, with its action count', async () => {
		const done = runRow('succeeded', {
			finished_at: '2026-11-01T10:01:00.000Z',
		})
		const fetchMock = mockApi({
			...BASE,
			[`GET /api/v1/cards/${ROOT}`]: {
				card: root,
				comments: [
					{
						id: 'final',
						author_subject: 'agent',
						author_actor: 'agent:veille-légale-(lead)',
						body: 'Voici le résultat final',
						created_at: '2026-11-01T10:00:50.000Z',
					},
					humanComment('after', 'Merci', AFTER),
				],
				runs: [done],
			},
			[`GET /api/v1/runs/${LIVE_RUN}/events`]: {
				events: [
					eventRow(1, 'tool_use', { id: 't', tool: 'chercher', input: {} }),
					eventRow(2, 'tool_result', {
						id: 't',
						succeeded: true,
						output: 'ok',
					}),
				],
				next_after: null,
			},
		})
		await open(ROOT)
		const toggle = await screen.findByRole('button', {
			name: /Travaillé pendant/,
		})
		const items = screen
			.getAllByRole('listitem')
			.map((item) => item.textContent ?? '')
		const finalAt = items.findIndex((t) =>
			t.includes('Voici le résultat final'),
		)
		const detailsAt = items.findIndex((t) => t.includes('Travaillé pendant'))
		const mercisAt = items.findIndex((t) => t.includes('Merci'))
		expect(detailsAt).toBe(finalAt)
		expect(items[finalAt]?.indexOf('Travaillé pendant')).toBeLessThan(
			items[finalAt]?.indexOf('Voici le résultat final') ?? 0,
		)
		expect(finalAt).toBeLessThan(mercisAt)
		expect(await screen.findByText('1 action')).toBeTruthy()
		expect(screen.queryByRole('button', { name: /chercher/ })).toBeNull()
		fireEvent.click(toggle)
		expect(await screen.findByRole('button', { name: /chercher/ })).toBeTruthy()
		expect(
			callsTo(fetchMock, 'GET', `/api/v1/runs/${LIVE_RUN}/events`),
		).toHaveLength(1)
		expect(screen.getAllByText('Voici le résultat final')).toHaveLength(1)
	})

	describe('attachments', () => {
		const STORED = {
			id: 'att-1',
			name: 'photo.png',
			media_type: 'image/png',
			size_bytes: 3,
			created_at: '2026-11-01T00:00:00Z',
		}

		it('shows the attachments of the description and of a comment', async () => {
			const pdf = {
				...STORED,
				id: 'att-2',
				name: 'rapport.pdf',
				media_type: 'application/pdf',
			}
			mockApi({
				...BASE,
				[`GET /api/v1/cards/${ROOT}`]: {
					card: { ...root, attachments: [pdf] },
					comments: [
						{
							id: 'cm1',
							author_subject: 'user-1',
							body: 'Voir la capture',
							attachments: [{ ...STORED, name: 'capture.png' }],
							created_at: new Date().toISOString(),
						},
					],
					runs: [],
				},
				'GET /api/v1/attachments/att-1/content': { status: 200, body: 'x' },
			})
			await open(ROOT)
			expect(
				await screen.findByRole('button', { name: 'Ouvrir rapport.pdf' }),
			).toBeTruthy()
			expect(
				await screen.findByRole('button', { name: 'Agrandir capture.png' }),
			).toBeTruthy()
		})

		it('sends the uploaded files with the reply', async () => {
			const fetchMock = mockApi({
				...BASE,
				'POST /api/v1/attachments': { status: 201, body: STORED },
				[`POST /api/v1/cards/${ROOT}/comments`]: {
					status: 201,
					body: {
						id: 'cm2',
						author_subject: 'user-1',
						body: 'Voici',
						attachments: [STORED],
						created_at: new Date().toISOString(),
					},
				},
			})
			await open(ROOT)
			const field = await screen.findByRole('textbox', { name: 'Message' })
			fireEvent.change(screen.getByLabelText('Choisir des fichiers'), {
				target: {
					files: [new File(['x'], 'photo.png', { type: 'image/png' })],
				},
			})
			await screen.findByRole('img', { name: 'photo.png' })
			await changeField(field, { target: { value: 'Voici' } })
			const send = screen.getByRole('button', { name: 'Envoyer' })
			await waitFor(() => expect(send.hasAttribute('disabled')).toBe(false))
			fireEvent.click(send)
			await waitFor(() =>
				expect(
					jsonBody(fetchMock, 'POST', `/api/v1/cards/${ROOT}/comments`),
				).toEqual({ body: 'Voici', attachment_ids: ['att-1'] }),
			)
			await waitFor(() =>
				expect(
					screen.queryByRole('button', { name: 'Retirer photo.png' }),
				).toBeNull(),
			)
		})
	})

	describe('delete', () => {
		const openMenu = async () => {
			const user = userEvent.setup()
			await user.click(
				await screen.findByRole('button', { name: 'Actions de la tâche' }),
			)
			await user.click(
				await screen.findByRole('menuitem', { name: 'Supprimer la tâche' }),
			)
		}

		it('asks for a confirmation that mentions the attachments, then deletes and goes back to the list', async () => {
			const fetchMock = mockApi({
				...BASE,
				[`DELETE /api/v1/cards/${ROOT}`]: { status: 204, body: undefined },
			})
			const { router } = await open(ROOT)
			await openMenu()
			const dialog = await screen.findByRole('alertdialog')
			expect(within(dialog).getByText(/pièces jointes/)).toBeTruthy()
			expect(
				fetchMock.mock.calls.some(([, init]) => init?.method === 'DELETE'),
			).toBe(false)
			fireEvent.click(
				within(dialog).getByRole('button', { name: 'Supprimer la tâche' }),
			)
			await waitFor(() => expect(router.state.location.pathname).toBe('/tasks'))
			expect(
				fetchMock.mock.calls.some(
					([url, init]) =>
						String(url).endsWith(`/api/v1/cards/${ROOT}`) &&
						init?.method === 'DELETE',
				),
			).toBe(true)
		})

		it('tells to stop the run first when the server answers 409', async () => {
			mockApi({
				...BASE,
				[`DELETE /api/v1/cards/${ROOT}`]: {
					status: 409,
					body: { code: 'run_active', message: 'x', status: 409 },
				},
			})
			const { router } = await open(ROOT)
			await openMenu()
			fireEvent.click(
				within(await screen.findByRole('alertdialog')).getByRole('button', {
					name: 'Supprimer la tâche',
				}),
			)
			expect(
				await screen.findByText(
					'Un run est en cours : arrête-le avant de supprimer la tâche.',
				),
			).toBeTruthy()
			expect(router.state.location.pathname).toBe(`/tasks/${ROOT}`)
		})

		it('cancels without deleting', async () => {
			const fetchMock = mockApi(BASE)
			await open(ROOT)
			await openMenu()
			fireEvent.click(
				within(await screen.findByRole('alertdialog')).getByRole('button', {
					name: 'Annuler',
				}),
			)
			expect(
				fetchMock.mock.calls.some(([, init]) => init?.method === 'DELETE'),
			).toBe(false)
		})
	})
})

describe('TaskPage routing', () => {
	const routing: Schemas.RoutingResponse = {
		agent_id: AGENT_SUB,
		reason: 'La tâche porte sur le registre des sociétés',
		fallback: null,
		router_model: 'router-small',
		cost_micros: 1100,
		changed_to_agent_id: null,
		changed_by: null,
		changed_at: null,
		created_at: new Date().toISOString(),
	}
	const routed = (extra: Partial<Schemas.RoutingResponse>) => ({
		...BASE,
		[`GET /api/v1/cards/${ROOT}`]: {
			card: { ...root, assignee_agent_id: AGENT_SUB },
			comments: [],
			runs: [],
			routing: { ...routing, ...extra },
		},
	})

	it('shows who got the task and why', async () => {
		mockApi(routed({}))
		await open(ROOT)
		const line = (await screen.findByText(/^Confié à/)).closest('p')
		expect(line?.textContent).toContain(
			'Confié à Registre : La tâche porte sur le registre des sociétés',
		)
		expect(
			within(line as HTMLElement).getByRole('button', { name: 'Changer' }),
		).toBeTruthy()
	})

	it('shows the fallback cause when the Généraliste got the task', async () => {
		mockApi(
			routed({ agent_id: AGENT_LEAD, reason: null, fallback: 'no_router' }),
		)
		await open(ROOT)
		const line = (await screen.findByText(/^Confié à/)).closest('p')
		expect(line?.textContent).toContain(
			"aucun modèle n'est choisi pour le Routeur",
		)
	})

	it('shows no routing line for a task assigned by hand', async () => {
		mockApi(BASE)
		await open(ROOT)
		await screen.findByRole('heading', { level: 1 })
		expect(screen.queryByText(/^Confié à/)).toBeNull()
	})

	it('Changer hands the task to the picked agent', async () => {
		const fetchMock = mockApi({
			...routed({}),
			[`POST /api/v1/cards/${ROOT}/routing/change`]: {
				routing: {
					...routing,
					changed_to_agent_id: AGENT_LEAD,
					changed_by: 'user-1',
					changed_at: new Date().toISOString(),
				},
				agent_run: null,
			},
		})
		await open(ROOT)
		const user = userEvent.setup()
		await user.click(await screen.findByRole('button', { name: 'Changer' }))
		expect(await screen.findByText('Confier à un autre agent')).toBeTruthy()
		await user.click(
			await screen.findByRole('menuitemradio', { name: /Veille légale/ }),
		)
		await waitFor(() =>
			expect(
				jsonBody(fetchMock, 'POST', `/api/v1/cards/${ROOT}/routing/change`),
			).toEqual({ agent_id: AGENT_LEAD }),
		)
		expect(await screen.findByText(/^Confiée à Veille légale/)).toBeTruthy()
	})

	it('Changer reports a paused agent', async () => {
		mockApi({
			...routed({}),
			[`POST /api/v1/cards/${ROOT}/routing/change`]: {
				status: 422,
				body: { code: 'agent_paused', message: 'agent_paused' },
			},
		})
		await open(ROOT)
		const user = userEvent.setup()
		await user.click(await screen.findByRole('button', { name: 'Changer' }))
		await user.click(
			await screen.findByRole('menuitemradio', { name: /Veille légale/ }),
		)
		expect(await screen.findByText('Cet agent est en pause.')).toBeTruthy()
	})
})

const PROD_INSTANCE = {
	id: 'i1',
	client_id: 'c1',
	kind: 'odoo_json2',
	name: 'Odoo prod',
	environment: 'production',
	base_url: 'https://acme.odoo.com',
	database: null,
	login: null,
	secret_preview: '…c3d4',
	server_version: '19.0',
	checked_at: null,
	created_by: 'ada',
	created_at: '2026-10-16T09:00:00Z',
	updated_at: '2026-10-16T09:00:00Z',
	archived_at: null,
}

const JOURNAL_ACTION = {
	id: 'ac1',
	run_id: 'run-1',
	card_id: ROOT,
	instance_id: 'i1',
	instance_name: 'Odoo prod',
	instance_environment: 'production',
	instance_kind: 'odoo_json2',
	actor: 'agent',
	tool: 'odoo_write',
	access: 'write',
	target: { model: 'res.partner', ids: [2] },
	arguments: {},
	outcome: 'succeeded',
	revertible: true,
	created_at: new Date().toISOString(),
}

const call = (
	fetchMock: ReturnType<typeof mockApi>,
	method: string,
	path: string,
) =>
	fetchMock.mock.calls.find(
		([url, init]) =>
			init?.method === method && new URL(String(url)).pathname === path,
	)

describe('TaskPage integrations', () => {
	it('confides the task to the Intervenant with grants and the production confirmation', async () => {
		const fetchMock = mockApi({
			...BASE,
			'GET /api/v1/clients/c1/integrations': { items: [PROD_INSTANCE] },
			[`POST /api/v1/cards/${ROOT}/interventions`]: {
				status: 202,
				body: { run_id: 'run-9', card: root },
			},
		})
		await open(ROOT)
		const user = userEvent.setup()
		await user.click(
			await screen.findByRole('button', { name: 'Actions de la tâche' }),
		)
		await user.click(
			await screen.findByRole('menuitem', { name: 'Intervenir' }),
		)
		const dialog = await screen.findByRole('dialog')
		await user.click(
			await within(
				await within(dialog).findByRole('radiogroup', { name: 'Odoo prod' }),
			).findByRole('radio', { name: 'Écriture' }),
		)
		const send = within(dialog).getByRole('button', { name: 'Confier' })
		expect((send as HTMLButtonElement).disabled).toBe(true)
		await user.click(
			within(dialog).getByLabelText('J’autorise l’écriture en production'),
		)
		await user.click(send)
		await waitFor(() =>
			expect(call(fetchMock, 'POST', `/api/v1/cards/${ROOT}/interventions`)),
		)
		const posted = call(
			fetchMock,
			'POST',
			`/api/v1/cards/${ROOT}/interventions`,
		)
		expect(JSON.parse(String(posted?.[1]?.body))).toEqual({
			grants: [{ instance_id: 'i1', access: 'write' }],
			expected_version: 7,
			confirm_production_writes: true,
		})
	})

	it('shows the French message of a production write refusal', async () => {
		mockApi({
			...BASE,
			'GET /api/v1/clients/c1/integrations': { items: [PROD_INSTANCE] },
			[`POST /api/v1/cards/${ROOT}/interventions`]: {
				status: 422,
				body: {
					code: 'production_write_not_confirmed',
					message: 'confirm',
					status: 422,
				},
			},
		})
		await open(ROOT)
		const user = userEvent.setup()
		await user.click(
			await screen.findByRole('button', { name: 'Actions de la tâche' }),
		)
		await user.click(
			await screen.findByRole('menuitem', { name: 'Intervenir' }),
		)
		const dialog = await screen.findByRole('dialog')
		await user.click(
			await within(
				await within(dialog).findByRole('radiogroup', { name: 'Odoo prod' }),
			).findByRole('radio', { name: 'Écriture' }),
		)
		await user.click(
			within(dialog).getByLabelText('J’autorise l’écriture en production'),
		)
		await user.click(within(dialog).getByRole('button', { name: 'Confier' }))
		expect(
			await within(dialog).findByText(
				'Cochez l’autorisation d’écriture en production.',
			),
		).toBeTruthy()
	})

	it('lists the journal and reverts a production action with the confirmation', async () => {
		const fetchMock = mockApi({
			...BASE,
			[`GET /api/v1/cards/${ROOT}/integration-actions`]: {
				items: [JOURNAL_ACTION],
			},
			'POST /api/v1/integration-actions/ac1/revert': {
				items: [{ ...JOURNAL_ACTION, id: 'ac2', reverts_action_id: 'ac1' }],
			},
		})
		await open(ROOT)
		const user = userEvent.setup()
		expect(await screen.findByText('Journal des actions')).toBeTruthy()
		await user.click(await screen.findByRole('button', { name: 'Annuler' }))
		const dialog = await screen.findByRole('alertdialog')
		await user.click(
			within(dialog).getByLabelText('J’autorise l’écriture en production'),
		)
		await user.click(
			within(dialog).getByRole('button', { name: 'Annuler l’action' }),
		)
		await waitFor(() =>
			expect(call(fetchMock, 'POST', '/api/v1/integration-actions/ac1/revert')),
		)
		const posted = call(
			fetchMock,
			'POST',
			'/api/v1/integration-actions/ac1/revert',
		)
		expect(JSON.parse(String(posted?.[1]?.body))).toEqual({
			confirm_production: true,
		})
	})
})
