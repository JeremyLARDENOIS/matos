import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { renderAtPath } from '#/components/layout/test-router'
import { AuditPage } from '#/domain/audit/feature/audit-page'
import { formatCents } from '#/domain/audit/model'
import { AUDIT_TABS, type AuditTab } from '#/domain/audit/tabs'
import { ADMIN_ROLE } from '#/domain/identity/roles'
import { clearAuth, setAuth } from '#/store/auth.store'
import {
	type MockRoutes,
	mockApi,
	withQueryClient,
} from '#/test-utils/api-mock'
import { pickOption } from '#/test-utils/select'

const EXTRA = ['/audit/{-$tab}', '/tasks/$taskId']
const NOW = Date.now()
const ago = (minutes: number) => new Date(NOW - minutes * 60_000).toISOString()

const AGENT_ID = 'a0000000-0000-4000-8000-000000000001'

const event = (id: string, extra: Record<string, unknown> = {}) => ({
	id,
	topic: 'card',
	type: 'card.moved',
	occurred_at: ago(5),
	actor: { kind: 'agent', id: AGENT_ID, name: 'Iris (Relais retours)' },
	summary: 'a déplacé la tâche',
	severity: 'info',
	payload: {},
	...extra,
})

const jwt = (claims: unknown) =>
	`e30.${btoa(JSON.stringify(claims)).replace(/=+$/, '')}.sig`

const plain = (text: string) => text.replace(/\s/g, ' ')

const ADMIN_TOKEN = jwt({ realm_access: { roles: [ADMIN_ROLE] } })

const budget = (extra: Record<string, unknown> = {}) => ({
	id: 'b-org',
	override_cents: 0,
	scope: 'organization',
	monthly_limit_cents: 40_000,
	alert_threshold_percent: 80,
	spent_micros: 100_000_000,
	percent: 25,
	alert: false,
	exceeded: false,
	updated_by: 'admin',
	updated_at: ago(60),
	...extra,
})

const BUDGETS = {
	month_start: '2026-11-01',
	month_end: '2026-12-01',
	spent_micros: 100_000_000,
	reserved_micros: 50_000_000,
	overrides: [
		{
			id: 'o1',
			budget_id: 'b-iris',
			extra_cents: 2_500,
			reason: 'Pic de retours',
			granted_by: 'Camille',
			created_at: ago(10),
			expires_at: '2026-12-31T00:00:00Z',
		},
	],
	items: [
		budget(),
		budget({
			id: 'b-iris',
			scope: 'agent',
			agent_id: AGENT_ID,
			agent_name: 'Iris (Relais retours)',
			monthly_limit_cents: 10_000,
			percent: 100,
			alert: true,
			exceeded: true,
		}),
	],
}

const BASE: MockRoutes = {
	'GET /api/v1/team/agents': {
		items: [{ id: AGENT_ID, name: 'Iris (Relais retours)', hue: 120 }],
	},
	'GET /api/v1/audit/events': {
		items: [
			event('e1'),
			event('e2', {
				actor: { kind: 'member', id: 'u1', name: 'Baptiste Parmantier' },
				summary: 'a lu la tâche NAT-679',
				severity: 'critical',
			}),
		],
		next_cursor: 'cursor-2',
	},
	'GET /api/v1/runs': {
		items: [
			{
				id: 'r1',
				status: 'failed',
				initiated_by: 'u1',
				pipeline: [],
				created_at: ago(30),
				started_at: ago(30),
				finished_at: ago(27),
				title: 'Sonde de mise en page',
				failure: 'timeout du build',
				card_id: 'c1',
				agent: { id: AGENT_ID, name: 'Iris (Relais retours)' },
			},
		],
		total: 1,
	},
	'GET /api/v1/analytics/costs': {
		rows: [
			{
				key: AGENT_ID,
				runs: 4,
				input_tokens: 12_000,
				output_tokens: 3_000,
				cost_micros: 1_500_000,
			},
		],
		total: {
			input_tokens: 12_000,
			output_tokens: 3_000,
			cost_micros: 1_500_000,
		},
	},
	'GET /api/v1/budgets': BUDGETS,
}

afterEach(() => {
	vi.unstubAllGlobals()
	clearAuth()
})

async function open(tab: AuditTab, routes: MockRoutes = BASE) {
	const fetchMock = mockApi(routes)
	await renderAtPath(
		withQueryClient(<AuditPage tab={tab} />),
		`/audit/${tab}`,
		EXTRA,
	)
	await screen.findByRole('heading', { name: 'Audit' })
	return fetchMock
}

const calls = (fetchMock: ReturnType<typeof mockApi>, path: string) =>
	fetchMock.mock.calls
		.map(([input, init]) => ({ url: new URL(String(input)), init }))
		.filter(({ url }) => url.pathname === path)

describe('AuditPage', () => {
	it('renders the tabs without any demo notice', async () => {
		await open('activite')
		const nav = screen.getByRole('navigation', { name: "Sections de l'audit" })
		expect(within(nav).getAllByRole('link')).toHaveLength(AUDIT_TABS.length)
		expect(screen.queryByText(/démonstration/i)).toBeNull()
	})

	it('lists the audit events and loads the next page with the cursor', async () => {
		const fetchMock = await open('activite')
		expect(await screen.findByText('a lu la tâche NAT-679')).toBeTruthy()
		expect(screen.getByText('Baptiste Parmantier')).toBeTruthy()
		await userEvent.click(screen.getByRole('button', { name: 'Charger plus' }))
		await waitFor(() =>
			expect(calls(fetchMock, '/api/v1/audit/events')).toHaveLength(2),
		)
		const last = calls(fetchMock, '/api/v1/audit/events')[1]
		expect(last?.url.searchParams.get('cursor')).toBe('cursor-2')
	})

	it('shows the decision and the cost, and opens a row on its facts', async () => {
		const user = userEvent.setup()
		await open('activite', {
			...BASE,
			'GET /api/v1/audit/events': {
				items: [
					event('e1', {
						type: 'approval.decided',
						summary: 'a refusé la poussée sur main',
						severity: 'critical',
						payload: {
							status: 'rejected',
							reason: 'Écriture hors fix/* interdite',
						},
					}),
					event('e2', {
						type: 'run.step_finished',
						summary: 'a terminé une étape',
						severity: 'success',
						payload: { cost_micros: 80_000, initiated_by: 'nathael' },
						card_id: 'c0ffee00-0000-4000-8000-000000000001',
					}),
				],
				next_cursor: null,
			},
		})
		const journal = await screen.findByRole('list', { name: 'Journal' })
		const refused = within(journal).getByText('a refusé la poussée sur main')
		const row = refused.closest('li') as HTMLElement
		expect(within(row).getByText('Refusé')).toBeTruthy()
		expect(within(row).getByText('Critique')).toBeTruthy()
		expect(within(row).getByText('approval.decided')).toBeTruthy()
		const step = within(journal).getByText('a terminé une étape')
		const stepRow = step.closest('li') as HTMLElement
		expect(
			within(stepRow).getByText(/run\.step_finished → tâche c0ffee00/),
		).toBeTruthy()
		expect(plain(within(stepRow).getByText(/\$/).textContent ?? '')).toMatch(
			/0,08/,
		)
		const details = step.closest('details') as HTMLDetailsElement
		expect(details.open).toBe(false)
		await user.click(step)
		expect(details.open).toBe(true)
		expect(within(details).getByText(`agent:${AGENT_ID}`)).toBeTruthy()
		expect(within(details).getByText('user:nathael (act)')).toBeTruthy()
		expect(
			within(details)
				.getByRole('link', { name: 'Voir la tâche' })
				.getAttribute('href'),
		).toBe('/tasks/c0ffee00-0000-4000-8000-000000000001')
		expect(within(row).getByText('Écriture hors fix/* interdite')).toBeTruthy()
	})

	it('filters the journal by agent', async () => {
		const fetchMock = await open('activite')
		await screen.findByText('a lu la tâche NAT-679')
		await pickOption(
			screen.getByRole('combobox', { name: 'Filtrer le journal par agent' }),
			AGENT_ID,
		)
		await waitFor(() =>
			expect(
				calls(fetchMock, '/api/v1/audit/events')
					.at(-1)
					?.url.searchParams.get('agent_id'),
			).toBe(AGENT_ID),
		)
	})

	it('shows an empty journal', async () => {
		await open('activite', {
			...BASE,
			'GET /api/v1/audit/events': { items: [], next_cursor: null },
		})
		expect(await screen.findByText('Aucun événement')).toBeTruthy()
		expect(screen.queryByRole('button', { name: 'Charger plus' })).toBeNull()
	})

	it('renders the timeline with severity markers', async () => {
		await open('chronologie')
		expect(await screen.findByText('a lu la tâche NAT-679')).toBeTruthy()
		expect(screen.getByRole('img', { name: 'Critique' })).toBeTruthy()
		expect(screen.getByRole('img', { name: 'Information' })).toBeTruthy()
	})

	it('renders the runs with their agent and filters them', async () => {
		const fetchMock = await open('runs')
		expect(await screen.findByText('Sonde de mise en page')).toBeTruthy()
		expect(screen.getByText('Iris')).toBeTruthy()
		expect(screen.getByText('échec', { selector: 'span' })).toBeTruthy()
		expect(screen.getByText('3 min 00')).toBeTruthy()
		expect(
			screen
				.getByRole('link', { name: 'Sonde de mise en page' })
				.getAttribute('href'),
		).toBe('/tasks/c1')
		await pickOption(
			screen.getByRole('combobox', { name: 'Filtrer par statut' }),
			'failed',
		)
		await pickOption(
			screen.getByRole('combobox', { name: 'Filtrer par agent' }),
			AGENT_ID,
		)
		await waitFor(() => {
			const last = calls(fetchMock, '/api/v1/runs').at(-1)
			expect(last?.url.searchParams.get('status')).toBe('failed')
			expect(last?.url.searchParams.get('agent_id')).toBe(AGENT_ID)
		})
	})

	it('renders the cost tiles and the by-agent table without cache column', async () => {
		const fetchMock = await open('couts')
		expect(await screen.findByText('Dépense du mois')).toBeTruthy()
		expect(screen.getByText('25 %')).toBeTruthy()
		expect(await screen.findByText('Iris')).toBeTruthy()
		expect(
			screen.queryByRole('columnheader', { name: 'Dont cache' }),
		).toBeNull()
		const costs = calls(fetchMock, '/api/v1/analytics/costs')[0]
		expect(costs?.url.searchParams.get('by')).toBe('agent')
	})

	it('renders one budget row per scope', async () => {
		await open('budgets')
		expect(await screen.findByText('Organisation')).toBeTruthy()
		expect(screen.getAllByRole('progressbar')).toHaveLength(2)
		expect(screen.getByText('Dépassé')).toBeTruthy()
	})

	it('shows the reserved amount and the active overrides', async () => {
		await open('budgets')
		expect(await screen.findByText('Réservé en cours')).toBeTruthy()
		expect(screen.getByText(plain(formatCents(5_000)))).toBeTruthy()
		expect(
			screen.getByText(
				new RegExp(
					`Dérogation de \\+${plain(formatCents(2_500)).replace('$', '\\$')} : Pic de retours`,
				),
			),
		).toBeTruthy()
		expect(screen.getByText(/par Camille/)).toBeTruthy()
		expect(screen.getByText(/jusqu'au 31 décembre 2026/)).toBeTruthy()
	})

	it('hides the override button from non-admins', async () => {
		await open('budgets')
		await screen.findByText('Réservé en cours')
		expect(
			screen.queryByRole('button', { name: /Accorder une dérogation/ }),
		).toBeNull()
	})

	it('lets an admin grant an override and refreshes the budgets', async () => {
		const fetchMock = mockApi({
			...BASE,
			'POST /api/v1/budgets/b-iris/overrides': {
				status: 201,
				body: { ...BUDGETS.overrides[0], resumed_run_ids: [] },
			},
		})
		setAuth({ accessToken: ADMIN_TOKEN, isAuthenticated: true })
		await renderAtPath(
			withQueryClient(<AuditPage tab="budgets" />),
			'/audit/budgets',
			EXTRA,
		)
		await userEvent.click(
			await screen.findByRole('button', {
				name: 'Accorder une dérogation : Iris (Relais retours)',
			}),
		)
		const dialog = await screen.findByRole('dialog')
		await userEvent.click(
			within(dialog).getByRole('button', { name: 'Accorder' }),
		)
		expect(
			await within(dialog).findByText(/Motif requis|Montant invalide/),
		).toBeTruthy()
		await userEvent.type(
			within(dialog).getByRole('textbox', { name: /Montant/ }),
			'12,5',
		)
		await userEvent.type(
			within(dialog).getByRole('textbox', { name: /Motif/ }),
			'Campagne',
		)
		const before = calls(fetchMock, '/api/v1/budgets').length
		await userEvent.click(
			within(dialog).getByRole('button', { name: 'Accorder' }),
		)
		await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
		const post = calls(fetchMock, '/api/v1/budgets/b-iris/overrides')[0]
		expect(post?.init?.method).toBe('POST')
		expect(JSON.parse(String(post?.init?.body))).toEqual({
			extra_cents: 1_250,
			reason: 'Campagne',
		})
		await waitFor(() =>
			expect(calls(fetchMock, '/api/v1/budgets').length).toBeGreaterThan(
				before,
			),
		)
	})

	it('shows the refusal when the API answers 403', async () => {
		mockApi({
			...BASE,
			'POST /api/v1/budgets/b-org/overrides': {
				status: 403,
				body: { code: 'forbidden', message: 'forbidden', status: 403 },
			},
		})
		setAuth({ accessToken: ADMIN_TOKEN, isAuthenticated: true })
		await renderAtPath(
			withQueryClient(<AuditPage tab="budgets" />),
			'/audit/budgets',
			EXTRA,
		)
		await userEvent.click(
			await screen.findByRole('button', {
				name: 'Accorder une dérogation : Organisation',
			}),
		)
		const dialog = await screen.findByRole('dialog')
		await userEvent.type(
			within(dialog).getByRole('textbox', { name: /Montant/ }),
			'5',
		)
		await userEvent.type(
			within(dialog).getByRole('textbox', { name: /Motif/ }),
			'Test',
		)
		await userEvent.click(
			within(dialog).getByRole('button', { name: 'Accorder' }),
		)
		expect(
			await within(dialog).findByText(
				'Seuls les administrateurs de Matos peuvent accorder une dérogation.',
			),
		).toBeTruthy()
	})

	it('badges a run paused by the budget', async () => {
		await open('runs', {
			...BASE,
			'GET /api/v1/runs': {
				items: [
					{
						id: 'r2',
						status: 'paused',
						paused_reason: 'budget',
						initiated_by: 'u1',
						pipeline: [],
						created_at: ago(5),
						title: 'Run en pause',
					},
					{
						id: 'r3',
						status: 'paused',
						initiated_by: 'u1',
						pipeline: [],
						created_at: ago(5),
						title: 'Autre pause',
					},
				],
				total: 2,
			},
		})
		expect(
			await screen.findByText('En pause : budget atteint', {
				selector: 'span',
			}),
		).toBeTruthy()
		expect(screen.getByText('en pause', { selector: 'span' })).toBeTruthy()
	})

	it('saves the whole budget set', async () => {
		const fetchMock = await open('budgets', {
			...BASE,
			'PUT /api/v1/budgets': BUDGETS,
		})
		await userEvent.click(
			await screen.findByRole('button', { name: 'Modifier les budgets' }),
		)
		const limit = screen.getByRole('textbox', {
			name: 'Limite mensuelle (USD) : Organisation',
		})
		await userEvent.clear(limit)
		await userEvent.type(limit, '500')
		await userEvent.click(screen.getByRole('button', { name: 'Enregistrer' }))
		await waitFor(() =>
			expect(
				calls(fetchMock, '/api/v1/budgets').some(
					({ init }) => init?.method === 'PUT',
				),
			).toBe(true),
		)
		const put = calls(fetchMock, '/api/v1/budgets').find(
			({ init }) => init?.method === 'PUT',
		)
		expect(JSON.parse(String(put?.init?.body))).toEqual({
			organization: {
				monthly_limit_cents: 50_000,
				alert_threshold_percent: 80,
			},
			agents: [
				{
					agent_id: AGENT_ID,
					monthly_limit_cents: 10_000,
					alert_threshold_percent: 80,
				},
			],
			members: [],
		})
		expect(
			await screen.findByRole('button', { name: 'Modifier les budgets' }),
		).toBeTruthy()
	})

	it('explains that only admins can change budgets', async () => {
		await open('budgets', {
			...BASE,
			'PUT /api/v1/budgets': {
				status: 403,
				body: { code: 'forbidden', message: 'forbidden', status: 403 },
			},
		})
		await userEvent.click(
			await screen.findByRole('button', { name: 'Modifier les budgets' }),
		)
		await userEvent.click(screen.getByRole('button', { name: 'Enregistrer' }))
		expect(
			await screen.findByText(
				'Seuls les administrateurs de Matos peuvent modifier les budgets.',
			),
		).toBeTruthy()
	})

	it('shows an error when the journal cannot load', async () => {
		await open('activite', {
			...BASE,
			'GET /api/v1/audit/events': {
				status: 500,
				body: { code: 'x', message: 'x', status: 500 },
			},
		})
		expect(
			await screen.findByText('Impossible de charger le journal.'),
		).toBeTruthy()
	})
})
