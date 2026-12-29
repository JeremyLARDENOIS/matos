import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { renderAtPath } from '#/components/layout/test-router'
import { DashboardPage } from '#/domain/dashboard/feature/dashboard-page'
import { clearAuth } from '#/store/auth.store'
import { mockApi, withQueryClient } from '#/test-utils/api-mock'
import { CHIEF, LEGAL } from '#/test-utils/team-agents'

const EXTRA = [
	'/agents/$agentId/{-$tab}',
	'/agents/nouveau',
	'/audit/{-$tab}',
	'/routines/nouvelle',
	'/tasks',
	'/tasks/$taskId',
	'/tasks/nouvelle',
	'/transcripts/nouveau',
]

const NOW = Date.now()
const ago = (minutes: number) => new Date(NOW - minutes * 60_000).toISOString()
const today = new Date().toISOString().slice(0, 10)

const run = (id: string, extra: Record<string, unknown> = {}) => ({
	id,
	status: 'succeeded',
	initiated_by: 'user-1',
	pipeline: [],
	created_at: ago(30),
	title: `Run ${id}`,
	...extra,
})

const card = (id: string, column: string, title: string, minutes: number) => ({
	id,
	column,
	title,
	description: '',
	labels: [],
	acceptance_criteria: [],
	priority: 'normal',
	created_at: ago(minutes),
	updated_at: ago(minutes),
	created_by_subject: 'u',
	version: 1,
	project: { id: 'p1', name: 'Site vitrine' },
})

const FULL = {
	'GET /api/v1/runs/active': {
		items: [
			{
				run: run('r1', {
					status: 'running',
					card_id: 'c-aaa',
					title: 'Revue de code',
					started_at: ago(5),
				}),
				cost_micros: 0,
				input_tokens: 0,
				output_tokens: 0,
				steps_done: 1,
				steps_total: 3,
				current_step: { agent: 'Iris', kind: 'agent', started_at: ago(1) },
			},
			{
				run: run('r2', { status: 'queued', created_at: ago(120), title: null }),
				cost_micros: 0,
				input_tokens: 0,
				output_tokens: 0,
				steps_done: 0,
				steps_total: 2,
			},
		],
	},
	'GET /api/v1/runs': {
		items: [
			run('r3', {
				status: 'failed',
				failure: 'timeout du build',
				agent: { id: 'a-dev', name: 'Exécutant' },
			}),
			run('r4'),
		],
		total: 42,
	},
	'GET /api/v1/analytics/costs': {
		rows: [
			{
				key: today,
				runs: 6,
				input_tokens: 1500,
				output_tokens: 500,
				cost_micros: 2_500_000,
			},
		],
		total: { input_tokens: 1500, output_tokens: 500, cost_micros: 2_500_000 },
	},
	'GET /api/v1/cards': {
		items: [
			card('c1', 'in_progress', 'Corriger le SEO', 10),
			card('c2', 'todo', 'Rédiger la newsletter', 20),
			card('c3', 'proposed', 'Idée de refonte', 30),
			card('c4', 'done', 'Livrer le site', 40),
		],
	},
	'GET /api/v1/approvals': {
		items: [
			{ id: 'ap1', title: 'Ouvrir la PR de MAT-138' },
			{ id: 'ap2', title: 'Fusionner la PR #418' },
		],
		pending: 3,
	},
	'GET /api/v1/team/agents': { items: [CHIEF, LEGAL] },
	'GET /api/v1/analytics/costs/agents': {
		from: ago(60),
		to: ago(0),
		rows: [
			{
				agent_id: 'a-legal',
				name: LEGAL.name,
				cost_micros: 8_100_000,
				input_tokens: 0,
				output_tokens: 0,
				runs: 4,
			},
		],
		total: { cost_micros: 8_100_000, input_tokens: 0, output_tokens: 0 },
	},
	'GET /api/v1/projects': { items: [] },
	'GET /api/v1/audit/summary': {
		approvals_decided: 12,
		approvals_rejected: 3,
		approvals_pending_created: 20,
		runs_total: 40,
		runs_read_only: 10,
	},
}

const EMPTY = {
	'GET /api/v1/runs/active': { items: [] },
	'GET /api/v1/runs': { items: [], total: 0 },
	'GET /api/v1/analytics/costs': {
		rows: [],
		total: { input_tokens: 0, output_tokens: 0, cost_micros: 0 },
	},
	'GET /api/v1/cards': { items: [] },
	'GET /api/v1/approvals': { items: [], pending: 0 },
	'GET /api/v1/team/agents': { items: [] },
	'GET /api/v1/analytics/costs/agents': {
		from: ago(60),
		to: ago(0),
		rows: [],
		total: { cost_micros: 0, input_tokens: 0, output_tokens: 0 },
	},
}

const TITLE = 'Proposer. Valider. Tracer.'

afterEach(() => {
	vi.unstubAllGlobals()
	clearAuth()
})

async function renderDashboard(routes: Parameters<typeof mockApi>[0]) {
	mockApi(routes)
	const view = await renderAtPath(
		withQueryClient(<DashboardPage />),
		'/',
		EXTRA,
	)
	await screen.findByRole('heading', { level: 1, name: TITLE })
	return view
}

const section = (name: string) =>
	screen
		.getByRole('heading', { level: 2, name })
		.closest('section') as HTMLElement

const hrefOf = (name: string | RegExp, within_: HTMLElement = document.body) =>
	within(within_).getByRole('link', { name }).getAttribute('href')

describe('DashboardPage', () => {
	it('sums up who works and what waits for a decision', async () => {
		await renderDashboard(FULL)
		expect(
			await screen.findByText(
				'1 agent au travail · 1 tâche attend ta validation.',
			),
		).toBeTruthy()
		expect(screen.getByText('Temps réel')).toBeTruthy()
	})

	it('opens the composer for a new task', async () => {
		await renderDashboard(FULL)
		const form = screen.getByRole('form', { name: 'Nouvelle tâche' })
		expect(
			within(form).getByRole('textbox', {
				name: 'Que veux-tu confier à ton équipe ?',
			}),
		).toBeTruthy()
	})

	it('offers four starting points', async () => {
		await renderDashboard(FULL)
		const start = section('Commencer')
		expect(hrefOf(/Déposer un transcript/, start)).toBe('/transcripts/nouveau')
		expect(hrefOf(/Lancer un chantier/, start)).toBe('/worksites')
		expect(hrefOf(/Créer une routine/, start)).toBe('/routines/nouvelle')
		expect(hrefOf(/Recruter un agent/, start)).toBe('/agents/nouveau')
	})

	it('lists proposed tasks, failed runs and pending approvals', async () => {
		await renderDashboard(FULL)
		expect(await screen.findByText('1 tâche proposée à valider')).toBeTruthy()
		const todo = section('À traiter')
		expect(within(todo).getByText('Idée de refonte')).toBeTruthy()
		expect(within(todo).getByText('1 exécution récente en échec')).toBeTruthy()
		expect(within(todo).getByText('Exécutant · timeout du build')).toBeTruthy()
		expect(within(todo).getByText('3 approbations en attente')).toBeTruthy()
		expect(
			within(todo).getByText('Ouvrir la PR de MAT-138 · Fusionner la PR #418'),
		).toBeTruthy()
		expect(hrefOf('Voir les tâches', todo)?.startsWith('/tasks')).toBe(true)
		expect(hrefOf('Voir les exécutions', todo)).toBe('/audit/runs')
		expect(hrefOf('Décider', todo)).toBe('/approvals')
	})

	it('shows the activity figures and switches the measure', async () => {
		await renderDashboard(FULL)
		const activity = section('Activité')
		await waitFor(() =>
			expect(
				within(activity).getByText('6 exécutions, 6 au plus haut le', {
					exact: false,
				}),
			).toBeTruthy(),
		)
		expect(within(activity).getByText('1 en cours, 1 à faire')).toBeTruthy()
		expect(within(activity).getByText('2 en cours')).toBeTruthy()
		expect(within(activity).getByText(/2,50/)).toBeTruthy()
		expect(within(activity).getByText('2 k jetons')).toBeTruthy()
		expect(
			within(activity).getByRole('img', {
				name: 'Exécutions par jour sur 14 jours',
			}),
		).toBeTruthy()
		expect(within(activity).getByText("Aujourd'hui")).toBeTruthy()

		await userEvent.click(within(activity).getByRole('tab', { name: 'Jetons' }))
		expect(
			within(activity).getByRole('img', {
				name: 'Jetons par jour sur 14 jours',
			}),
		).toBeTruthy()
		expect(
			within(activity).getByText('2 k jetons, dont 75 % en entrée'),
		).toBeTruthy()

		await userEvent.keyboard('{ArrowRight}')
		expect(
			within(activity)
				.getByRole('tab', { name: 'Coût' })
				.getAttribute('aria-selected'),
		).toBe('true')
		expect(
			within(activity).getByRole('img', {
				name: 'Coût par jour en dollars sur 14 jours',
			}),
		).toBeTruthy()
	})

	it('shows the team with state, model and spend', async () => {
		await renderDashboard(FULL)
		const team = section('Équipe')
		const legal = await within(team).findByRole('link', {
			name: /Veille légale/,
		})
		expect(legal.getAttribute('href')).toBe('/agents/a-legal')
		expect(within(legal).getByText('Au travail')).toBeTruthy()
		expect(within(legal).getByText('Claude Sonnet 5.5')).toBeTruthy()
		await waitFor(() => expect(within(legal).getByText(/8,10/)).toBeTruthy())
		const chief = within(team).getByRole('link', { name: /Chief of Staff/ })
		expect(within(chief).getByText('Disponible')).toBeTruthy()
		expect(within(chief).getByText('CEO · attend une mission')).toBeTruthy()
	})

	it('sums up the guardrails and links the audit log', async () => {
		await renderDashboard(FULL)
		const footer = screen.getByRole('contentinfo')
		await waitFor(() =>
			expect(within(footer).getByText('décisions')).toBeTruthy(),
		)
		expect(within(footer).getByText('12')).toBeTruthy()
		expect(within(footer).getByText('écritures refusées')).toBeTruthy()
		expect(within(footer).getByText('3')).toBeTruthy()
		expect(within(footer).getByText('10 / 40')).toBeTruthy()
		expect(
			within(footer).getByText(/exécutions en lecture seule \(25/),
		).toBeTruthy()
		expect(within(footer).getByText('Garde-fous · 14 jours')).toBeTruthy()
		expect(hrefOf("Journal d'audit", footer)).toBe('/audit')
	})

	it('shows empty states without data', async () => {
		await renderDashboard(EMPTY)
		expect(
			await screen.findByText("Rien n'attend ta décision pour le moment."),
		).toBeTruthy()
		expect(screen.getByText('Aucune activité sur la période.')).toBeTruthy()
		expect(
			screen.getByText("Aucun agent dans l'équipe pour le moment."),
		).toBeTruthy()
		expect(
			screen.getByText(
				"Aucun agent au travail · aucune tâche n'attend ta validation.",
			),
		).toBeTruthy()
		expect(screen.queryByRole('img', { name: /par jour/ })).toBeNull()
	})

	it('shows errors without inventing figures', async () => {
		const failure = {
			status: 500,
			body: { code: 'x', message: 'x', status: 500 },
		}
		await renderDashboard(
			Object.fromEntries(Object.keys(EMPTY).map((key) => [key, failure])),
		)
		expect(
			await screen.findByText(
				'Impossible de charger ce qui attend une décision.',
			),
		).toBeTruthy()
		expect(screen.getByText("Impossible de charger l'activité.")).toBeTruthy()
		expect(screen.getByText("Impossible de charger l'équipe.")).toBeTruthy()
		expect(screen.getByText('Temps réel interrompu')).toBeTruthy()
		const activity = section('Activité')
		expect(within(activity).getAllByText('–').length).toBe(4)
	})

	it('shows a loading state before the responses', async () => {
		mockApi(FULL)
		vi.stubGlobal('fetch', () => new Promise(() => {}))
		await renderAtPath(withQueryClient(<DashboardPage />), '/', EXTRA)
		await screen.findByRole('heading', { level: 1, name: TITLE })
		expect(screen.getAllByText('Chargement…').length).toBeGreaterThan(0)
		expect(screen.queryByText('0')).toBeNull()
	})
})
