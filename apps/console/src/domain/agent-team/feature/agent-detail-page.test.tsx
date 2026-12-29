import { act, cleanup, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, describe, expect, it, vi } from 'vitest'
import type { Schemas } from '#/api/api.client'
import { renderAtPath } from '#/components/layout/test-router'
import { readBundle } from '#/domain/agent-team/agent-bundle'
import { AGENT_TABS } from '#/domain/agent-team/agent-tabs'
import { AgentDetailPage } from '#/domain/agent-team/feature/agent-detail-page'
import { ADMIN_ROLE } from '#/domain/identity/roles'
import { skill } from '#/domain/skills/test-fixtures'
import { source } from '#/domain/sources/test-fixtures'
import { card } from '#/domain/tasks/test-fixtures'
import { clearAuth, setAuth } from '#/store/auth.store'
import { agentBundle } from '#/test-utils/agent-bundle'
import { mockApi, withQueryClient } from '#/test-utils/api-mock'
import { chooseModel } from '#/test-utils/combobox'
import { HARNESS_LIST, keyResponse } from '#/test-utils/harnesses'
import { fieldValue, optionLabels, pickOption } from '#/test-utils/select'
import {
	DEV,
	identityOf,
	LEGAL,
	REGISTRE,
	TEAM,
	teamAgent,
	teamRoutes,
} from '#/test-utils/team-agents'

const EXTRA = [
	'/connectors/{-$tab}',
	'/sources/$sourceId/{-$tab}',
	'/agents',
	'/agents/organigramme',
	'/agents/$agentId/{-$tab}',
	'/tasks',
	'/tasks/$taskId',
	'/tasks/nouvelle',
	'/skills',
	'/providers',
	'/runners',
]

const RUNNER: Schemas.RunnerResponse = {
	id: 'poste',
	name: 'Poste',
	labels: [],
	harnesses: [{ cli: 'claude', version: '2.1.0', signed_in: true }],
	heartbeat_secs: 30,
	last_seen_at: '2026-12-05T10:00:00Z',
	online: true,
}

const PERSO = 'Perso · Claude Code (personnel)'

const MY_PROVIDERS: Schemas.UserProviderListResponse = {
	providers: [
		{
			kind: 'anthropic',
			strategy: 'priority',
			default_model: null,
			is_default: false,
			keys: [
				keyResponse('anthropic', {
					id: 'claude-perso',
					label: 'Perso',
					auth: 'subscription',
				}),
			],
		},
	],
}

type Page = Parameters<typeof AgentDetailPage>[0]
type Routes = Parameters<typeof mockApi>[0]

async function open(props: Page, extra: Routes = {}, agent = DEV) {
	const fetchMock = mockApi({
		...teamRoutes(agent),
		[`PATCH /api/v1/team/agents/${agent.id}`]: { ...agent, revision: 2 },
		'GET /api/v1/harnesses': HARNESS_LIST,
		'GET /api/v1/me/providers': MY_PROVIDERS,
		'GET /api/v1/providers': { providers: [] },
		'GET /api/v1/cards': { items: [] },
		'GET /api/v1/runs/active': { items: [] },
		'GET /api/v1/runners': { items: [RUNNER] },
		'GET /api/v1/runs': { items: [], total: 0 },
		'GET /api/v1/analytics/costs/days': { rows: [], total: 0 },
		...extra,
	})
	const { router } = await renderAtPath(
		withQueryClient(<AgentDetailPage {...props} />),
		`/agents/${props.agentId}`,
		EXTRA,
	)
	await screen.findByRole('navigation', { name: "Sections de l'agent" })
	return Object.assign(fetchMock, { router })
}

function patches(fetchMock: ReturnType<typeof mockApi>, method = 'PATCH') {
	return fetchMock.mock.calls
		.filter(([, init]) => init?.method === method)
		.map(([url, init]) => ({
			path: new URL(String(url)).pathname,
			body: init?.body ? JSON.parse(String(init.body)) : undefined,
		}))
}

describe('agent detail page', () => {
	afterEach(() => {
		vi.unstubAllGlobals()
		clearAuth()
	})

	it('renders header and eleven tab links with the active one marked', async () => {
		await open({ agentId: 'a-dev', tab: 'skills' })
		const nav = screen.getByRole('navigation', { name: "Sections de l'agent" })
		for (const tab of AGENT_TABS)
			expect(within(nav).getByRole('link', { name: tab.label })).toBeTruthy()
		expect(
			within(nav)
				.getByRole('link', { name: 'Compétences' })
				.getAttribute('aria-current'),
		).toBe('page')
		expect(
			within(nav).getByRole('link', { name: 'Audit →' }).getAttribute('href'),
		).toBe('/audit/runs')
		for (const label of ['Définir comme principal', 'Lancer', 'Pause'])
			expect(screen.queryByRole('button', { name: label })).toBeNull()
		expect(screen.queryByText(/Données de démonstration/)).toBeNull()
	})

	it('shows the header on the overview only', async () => {
		await open({ agentId: 'a-dev' })
		expect(
			screen.getByRole('heading', { name: 'Dev (cycle autonome)' }),
		).toBeTruthy()
		expect(screen.getByRole('button', { name: "Plus d'actions" })).toBeTruthy()
		cleanup()
		await open({ agentId: 'a-dev', tab: 'skills' })
		expect(
			screen.queryByRole('heading', { name: 'Dev (cycle autonome)' }),
		).toBeNull()
		expect(screen.queryByText('Description Dev (cycle autonome)')).toBeNull()
		expect(screen.queryByRole('button', { name: "Plus d'actions" })).toBeNull()
	})

	it('exports the agent to a file from its menu', async () => {
		const saved: Array<{ name: string; blob: Blob }> = []
		let blob = new Blob()
		vi.spyOn(URL, 'createObjectURL').mockImplementation((source) => {
			blob = source as Blob
			return 'blob:agent'
		})
		vi.spyOn(URL, 'revokeObjectURL').mockImplementation(() => undefined)
		vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(
			function click(this: HTMLAnchorElement) {
				saved.push({ name: this.download, blob })
			},
		)
		await open(
			{ agentId: 'a-dev' },
			{ 'GET /api/v1/team/agents/a-dev/export': agentBundle() },
		)
		await userEvent.click(
			screen.getByRole('button', { name: "Plus d'actions" }),
		)
		await userEvent.click(
			await screen.findByRole('menuitem', { name: 'Exporter' }),
		)
		expect(
			await screen.findByText(/exporté, sans clé, mémoire ni historique/),
		).toBeTruthy()
		expect(saved.map(({ name }) => name)).toEqual(['agent-leads.json'])
		expect(readBundle((await saved[0]?.blob.text()) ?? '')).toEqual({
			ok: true,
			bundle: agentBundle(),
		})
		vi.restoreAllMocks()
	})

	it('says why an export failed', async () => {
		await open({ agentId: 'a-dev' })
		await userEvent.click(
			screen.getByRole('button', { name: "Plus d'actions" }),
		)
		await userEvent.click(
			await screen.findByRole('menuitem', { name: 'Exporter' }),
		)
		expect(await screen.findByText("Cet agent n'existe plus.")).toBeTruthy()
	})

	it('falls back to overview and shows the real identity', async () => {
		await open({ agentId: 'a-dev', tab: 'bogus' })
		expect(screen.getByRole('heading', { name: 'Configuration' })).toBeTruthy()
		expect(screen.queryByText('Clé publique')).toBeNull()
		expect(screen.getByText('Description Dev (cycle autonome)')).toBeTruthy()
		expect(screen.getByRole('link', { name: 'Chief of Staff' })).toBeTruthy()
		expect(
			screen
				.getByRole('link', { name: "Vue d'ensemble" })
				.getAttribute('aria-current'),
		).toBe('page')
	})

	it('invites to add a provider when none is available', async () => {
		const routes = {
			'GET /api/v1/me/providers': { providers: [] },
			'GET /api/v1/providers': { providers: [] },
		}
		const agent = { ...DEV, model: 'claude-sonnet-5-5' }
		await open({ agentId: 'a-dev' }, routes, agent)
		expect(
			(
				await screen.findByRole('link', { name: 'Fournisseur LLM manquant' })
			).getAttribute('href'),
		).toBe('/agents/a-dev/runtime')
		cleanup()
		await open({ agentId: 'a-dev', tab: 'runtime' }, routes, agent)
		expect(
			(
				await screen.findByRole('link', { name: 'Ajouter un fournisseur' })
			).getAttribute('href'),
		).toBe('/settings/providers')
	})

	it("shows the agent's FerrisKey client and its status", async () => {
		await open({ agentId: 'a-dev' })
		const section = (await screen.findByText('Identité FerrisKey')).closest(
			'section',
		) as HTMLElement
		expect(await within(section).findByText('matos-agent-a-dev')).toBeTruthy()
		expect(within(section).getByText('active')).toBeTruthy()
		expect(
			within(section).getByText("L'agent agit avec son propre client."),
		).toBeTruthy()
	})

	it('shows why a pending client is not created yet', async () => {
		await open(
			{ agentId: 'a-dev' },
			{
				'GET /api/v1/team/agents/a-dev/identity': identityOf(DEV, {
					status: 'pending',
					failure: 'agent identity: FerrisKey answered 503',
				}),
			},
		)
		expect(await screen.findByText('en attente')).toBeTruthy()
		expect(
			screen.getByText('agent identity: FerrisKey answered 503'),
		).toBeTruthy()
	})

	it('opens connectors for the legacy tools segment', async () => {
		await open({ agentId: 'a-dev', tab: 'tools' })
		expect(screen.getByText("Connecteurs de l'agent")).toBeTruthy()
	})

	it('lists the cards assigned to the agent and its active run', async () => {
		const own = card('c0ffee00-0000-4000-8000-000000000001', {
			title: 'Corriger le build',
			column: 'in_progress',
			assignee_agent_id: 'a-dev',
		})
		const fetchMock = await open(
			{ agentId: 'a-dev' },
			{
				'GET /api/v1/cards': { items: [own] },
				'GET /api/v1/runs/active': {
					items: [
						{
							cost_micros: 0,
							input_tokens: 0,
							output_tokens: 0,
							steps_done: 1,
							steps_total: 3,
							run: {
								id: 'r-1',
								card_id: own.id,
								title: 'Run du build',
								created_at: new Date().toISOString(),
								initiated_by: 'u',
								pipeline: [],
								status: 'running',
							},
						},
					],
				},
			},
		)
		expect(await screen.findByText('Corriger le build')).toBeTruthy()
		expect(
			await screen.findByRole('link', { name: /Run du build/ }),
		).toBeTruthy()
		expect(
			screen.getByRole('heading', { name: 'Exécution en cours' }),
		).toBeTruthy()
		expect(screen.getByText('Étape 2 sur 3')).toBeTruthy()
		expect(
			fetchMock.mock.calls.some(([url]) =>
				String(url).includes('assignee_agent_id=a-dev'),
			),
		).toBe(true)
	})

	it('counts the tasks beyond the six most recent', async () => {
		const items = Array.from({ length: 8 }, (_, i) =>
			card(`c0ffee00-0000-4000-8000-00000000001${i}`, {
				title: `Tâche ${i}`,
				assignee_agent_id: 'a-dev',
			}),
		)
		await open({ agentId: 'a-dev' }, { 'GET /api/v1/cards': { items } })
		expect(await screen.findByText('+2 autres tâches')).toBeTruthy()
		expect(
			screen.queryByRole('heading', { name: 'Exécution en cours' }),
		).toBeNull()
	})

	it('shows an empty task list on the overview', async () => {
		await open({ agentId: 'a-dev' })
		expect(
			await screen.findByText('Aucune tâche assignée à cet agent.'),
		).toBeTruthy()
		expect(
			screen.getByText('Aucune activité sur les 30 derniers jours.'),
		).toBeTruthy()
		expect(
			screen
				.getByRole('link', { name: 'Assigner une tâche' })
				.getAttribute('href'),
		).toBe('/tasks/nouvelle?agent=a-dev')
	})

	describe('usage', () => {
		const MINUTE = 60_000
		const ago = (days: number, minutes = 0) =>
			new Date(Date.now() - days * 86_400_000 + minutes * MINUTE).toISOString()
		const run = (
			id: string,
			cardId: string,
			days: number,
			status: Schemas.RunStatusResponse = 'succeeded',
		): Schemas.RunResponse => ({
			id,
			card_id: cardId,
			created_at: ago(days),
			started_at: ago(days),
			finished_at: ago(days, 10),
			initiated_by: 'u',
			pipeline: [],
			status,
		})
		const USAGE: Routes = {
			'GET /api/v1/runs': {
				items: [
					run('r-1', 'c-1', 2),
					run('r-2', 'c-1', 2, 'failed'),
					run('r-3', 'c-2', 3),
					run('r-4', 'c-3', 20),
				],
				total: 4,
			},
			'GET /api/v1/analytics/costs/days': {
				rows: [
					{
						day: ago(2).slice(0, 10),
						cost_micros: 1_500_000,
						input_tokens: 1,
						output_tokens: 1,
					},
				],
				total: 1,
			},
		}

		it('sums up the tasks, executions, time and cost of the period', async () => {
			const user = userEvent.setup()
			await open({ agentId: 'a-dev' }, USAGE)
			expect(await screen.findByRole('tab', { name: 'Tâches, 3' })).toBeTruthy()
			expect(screen.getByRole('tab', { name: 'Exécutions, 4' })).toBeTruthy()
			expect(
				screen.getByRole('tab', { name: 'Temps passé, 40 min' }),
			).toBeTruthy()
			expect(
				await screen.findByRole('tab', { name: /Coût, 1,50/ }),
			).toBeTruthy()
			expect(screen.getByText(/^75/)).toBeTruthy()

			await user.click(screen.getByRole('button', { name: '7 jours' }))
			expect(await screen.findByRole('tab', { name: /Tâches, 2/ })).toBeTruthy()
		})

		it('compares with the previous period only when the agent existed', async () => {
			const old = { ...DEV, created_at: ago(400) }
			await open({ agentId: 'a-dev' }, USAGE, old)
			const user = userEvent.setup()
			await user.click(await screen.findByRole('button', { name: '7 jours' }))
			expect(screen.queryByText(/vs 7 j avant/)).toBeNull()
			cleanup()

			const runs = [run('r-1', 'c-1', 2), run('r-2', 'c-1', 40)]
			const routes = { 'GET /api/v1/runs': { items: runs, total: 2 } }
			await open({ agentId: 'a-dev' }, routes, old)
			expect(
				await screen.findByRole('tab', {
					name: 'Tâches, 1, stable vs 30 j avant',
				}),
			).toBeTruthy()
			cleanup()

			await open({ agentId: 'a-dev' }, routes, { ...DEV, created_at: ago(45) })
			expect(await screen.findByRole('tab', { name: 'Tâches, 1' })).toBeTruthy()
		})

		it('charts the chosen measure and shows the day under the focus', async () => {
			const user = userEvent.setup()
			await open({ agentId: 'a-dev' }, USAGE)
			await user.click(await screen.findByRole('tab', { name: /Temps passé/ }))
			const chart = screen.getByRole('group', {
				name: 'Temps passé par jour, 30 jours',
			})
			const bars = within(chart).getAllByRole('button')
			expect(bars).toHaveLength(30)
			expect(bars.at(-3)?.getAttribute('aria-label')).toMatch(/: 20 min$/)
			act(() => bars.at(-1)?.focus())
			await user.keyboard('{ArrowLeft}{ArrowLeft}')
			const tooltip = within(chart).getByRole('tooltip')
			expect(within(tooltip).getByText('Dont échouées')).toBeTruthy()
			expect(within(tooltip).getByText('20 min')).toBeTruthy()
		})

		it('gives the same numbers as a table', async () => {
			const user = userEvent.setup()
			await open({ agentId: 'a-dev' }, USAGE)
			await user.click(
				await screen.findByRole('button', { name: 'Voir le tableau' }),
			)
			expect(screen.getAllByRole('row')).toHaveLength(31)
			expect(screen.getByRole('columnheader', { name: 'Coût' })).toBeTruthy()
		})

		it('keeps the activity readable when the cost is unavailable', async () => {
			await open(
				{ agentId: 'a-dev' },
				{
					...USAGE,
					'GET /api/v1/analytics/costs/days': {
						status: 403,
						body: { code: 'forbidden', message: 'no', status: 403 },
					},
				},
			)
			expect(await screen.findByRole('tab', { name: 'Coût, —' })).toBeTruthy()
			expect(screen.getByRole('tab', { name: 'Tâches, 3' })).toBeTruthy()
		})

		it('says when the activity cannot be loaded', async () => {
			await open(
				{ agentId: 'a-dev' },
				{
					'GET /api/v1/runs': {
						status: 500,
						body: { code: 'internal', message: 'boom', status: 500 },
					},
				},
			)
			expect(
				await screen.findByText("Impossible de charger l'activité."),
			).toBeTruthy()
		})
	})

	it('offers to resume only when the agent is paused', async () => {
		const user = userEvent.setup()
		await open({ agentId: 'a-dev' })
		await user.click(screen.getByRole('button', { name: "Plus d'actions" }))
		expect(
			await screen.findByRole('menuitem', { name: 'Archiver' }),
		).toBeTruthy()
		expect(screen.queryByRole('menuitem', { name: 'Reprendre' })).toBeNull()
	})

	it('resumes a paused agent from the actions menu', async () => {
		const user = userEvent.setup()
		const paused = { ...DEV, paused: true }
		const fetchMock = await open({ agentId: 'a-dev' }, {}, paused)
		expect(screen.getByText('Cet agent est en pause')).toBeTruthy()
		await user.click(screen.getByRole('button', { name: "Plus d'actions" }))
		await user.click(await screen.findByRole('menuitem', { name: 'Reprendre' }))
		await waitFor(() => expect(patches(fetchMock)).toHaveLength(1))
		expect(patches(fetchMock)[0]?.body).toEqual({
			paused: false,
			change_summary: 'reprise',
		})
	})

	describe('rename', () => {
		const RENAMED = {
			'PATCH /api/v1/team/agents/a-dev': { ...DEV, name: 'Relecteur' },
		}

		it('renames the agent from its header', async () => {
			const user = userEvent.setup()
			const fetchMock = await open({ agentId: 'a-dev' }, RENAMED)
			await user.click(screen.getByRole('button', { name: "Renommer l'agent" }))
			const input = screen.getByLabelText("Nom de l'agent")
			expect(document.activeElement).toBe(input)
			await user.keyboard('  Relecteur {Enter}')
			expect(
				await screen.findByText('Agent renommé en « Relecteur »'),
			).toBeTruthy()
			expect(patches(fetchMock)).toEqual([
				{
					path: '/api/v1/team/agents/a-dev',
					body: { name: 'Relecteur', change_summary: 'nom' },
				},
			])
			expect(screen.queryByLabelText("Nom de l'agent")).toBeNull()
		})

		it('starts on a double click on the name', async () => {
			const user = userEvent.setup()
			await open({ agentId: 'a-dev' })
			await user.dblClick(
				screen.getByRole('heading', { name: 'Dev (cycle autonome)' }),
			)
			const input = screen.getByLabelText("Nom de l'agent")
			expect(document.activeElement).toBe(input)
			expect((input as HTMLInputElement).value).toBe('Dev (cycle autonome)')
		})

		it('starts from the actions menu', async () => {
			const user = userEvent.setup()
			await open({ agentId: 'a-dev' })
			await user.click(screen.getByRole('button', { name: "Plus d'actions" }))
			await user.click(
				await screen.findByRole('menuitem', { name: 'Renommer' }),
			)
			const input = await screen.findByLabelText("Nom de l'agent")
			await waitFor(() => expect(document.activeElement).toBe(input))
		})

		it.each([
			['escape', 'Autre{Escape}'],
			['an empty name', '{Backspace}{Enter}'],
			['the same name', '{Enter}'],
		])('keeps the name on %s', async (_case, keys) => {
			const user = userEvent.setup()
			const fetchMock = await open({ agentId: 'a-dev' })
			await user.click(screen.getByRole('button', { name: "Renommer l'agent" }))
			await user.keyboard(keys)
			expect(screen.queryByLabelText("Nom de l'agent")).toBeNull()
			expect(
				screen.getByRole('heading', { name: /Dev \(cycle autonome\)/ }),
			).toBeTruthy()
			expect(patches(fetchMock)).toEqual([])
		})

		it('explains a refused rename', async () => {
			const user = userEvent.setup()
			await open(
				{ agentId: 'a-dev' },
				{
					'PATCH /api/v1/team/agents/a-dev': {
						status: 403,
						body: { code: 'forbidden', message: 'no', status: 403 },
					},
				},
			)
			await user.click(screen.getByRole('button', { name: "Renommer l'agent" }))
			await user.keyboard('Autre{Enter}')
			expect(
				await screen.findByText(
					'Seuls les administrateurs peuvent modifier les agents.',
				),
			).toBeTruthy()
		})
	})

	it('shows a loading state, then not-found on 404', async () => {
		mockApi({
			'GET /api/v1/team/agents': { items: TEAM },
			'GET /api/v1/team/agents/nope': {
				status: 404,
				body: { code: 'not_found', message: 'nope', status: 404 },
			},
		})
		await renderAtPath(
			withQueryClient(<AgentDetailPage agentId="nope" />),
			'/agents/nope',
			EXTRA,
		)
		expect(screen.getByText('Chargement…')).toBeTruthy()
		expect(await screen.findByText('Agent introuvable')).toBeTruthy()
	})

	it('shows an error state when loading fails', async () => {
		mockApi({
			'GET /api/v1/team/agents': { items: TEAM },
			'GET /api/v1/team/agents/a-dev': {
				status: 500,
				body: { code: 'internal', message: 'boom', status: 500 },
			},
		})
		await renderAtPath(
			withQueryClient(<AgentDetailPage agentId="a-dev" />),
			'/agents/a-dev',
			EXTRA,
		)
		expect(
			await screen.findByText("Impossible de charger l'agent."),
		).toBeTruthy()
	})

	describe('archive', () => {
		it('archives the agent', async () => {
			const user = userEvent.setup()
			const fetchMock = await open({ agentId: 'a-dev' })
			await user.click(screen.getByRole('button', { name: "Plus d'actions" }))
			await user.click(
				await screen.findByRole('menuitem', { name: 'Archiver' }),
			)
			expect(await screen.findByText('Dev archivé')).toBeTruthy()
			expect(patches(fetchMock)).toEqual([
				{
					path: '/api/v1/team/agents/a-dev',
					body: { archived: true, change_summary: 'archivage' },
				},
			])
		})

		it('restores an archived agent', async () => {
			const user = userEvent.setup()
			const archived = teamAgent('a-dev', 'Dev (cycle autonome)', {
				archived: true,
			})
			const fetchMock = await open({ agentId: 'a-dev' }, {}, archived)
			expect(screen.getByText('Archivé')).toBeTruthy()
			await user.click(screen.getByRole('button', { name: 'Restaurer' }))
			expect(await screen.findByText('Dev restauré')).toBeTruthy()
			expect(patches(fetchMock)[0]?.body).toEqual({
				archived: false,
				change_summary: 'restauration',
			})
		})
	})

	describe('instructions', () => {
		it('reads the instructions of the agent', async () => {
			await open({ agentId: 'a-dev', tab: 'instructions', mode: 'lire' })
			expect(screen.getByText(/^# Dev · Natalia/)).toBeTruthy()
			expect(screen.queryByText('Fichiers')).toBeNull()
			expect(
				screen.getByRole('link', { name: 'Éditer' }).getAttribute('href'),
			).toContain('mode=editer')
		})

		it('saves an edit through the API and lists it as a revision', async () => {
			const user = userEvent.setup()
			const fetchMock = await open({
				agentId: 'a-dev',
				tab: 'instructions',
				mode: 'editer',
			})
			expect(screen.queryByText('Modifications non enregistrées')).toBeNull()
			await user.type(screen.getByLabelText('Instructions'), ' plus')
			expect(screen.getByText('Modifications non enregistrées')).toBeTruthy()
			await user.click(screen.getByRole('button', { name: 'Enregistrer' }))
			expect(
				await screen.findByText('Enregistré · révision 2 créée'),
			).toBeTruthy()
			expect(patches(fetchMock)).toEqual([
				{
					path: '/api/v1/team/agents/a-dev',
					body: {
						instructions: '# Dev · Natalia plus',
						change_summary: 'instructions',
					},
				},
			])
		})

		it('cancels an edit without calling the API', async () => {
			const user = userEvent.setup()
			const fetchMock = await open({
				agentId: 'a-dev',
				tab: 'instructions',
				mode: 'editer',
			})
			await user.type(screen.getByLabelText('Instructions'), 'x')
			await user.click(screen.getByRole('button', { name: 'Annuler' }))
			expect(screen.queryByText('Modifications non enregistrées')).toBeNull()
			expect(patches(fetchMock)).toEqual([])
		})

		it('keeps the draft and explains a rejected save', async () => {
			const user = userEvent.setup()
			await open(
				{ agentId: 'a-dev', tab: 'instructions', mode: 'editer' },
				{
					'PATCH /api/v1/team/agents/a-dev': {
						status: 403,
						body: { code: 'forbidden', message: 'no', status: 403 },
					},
				},
			)
			await user.type(screen.getByLabelText('Instructions'), 'x')
			await user.click(screen.getByRole('button', { name: 'Enregistrer' }))
			expect(
				await screen.findByText(
					'Seuls les administrateurs peuvent modifier les agents.',
				),
			).toBeTruthy()
			expect(screen.getByText('Modifications non enregistrées')).toBeTruthy()
		})
	})

	describe('revisions', () => {
		it('shows the empty revisions state', async () => {
			await open(
				{ agentId: 'a-dev', tab: 'rev' },
				{ 'GET /api/v1/team/agents/a-dev/revisions': { items: [] } },
			)
			expect(await screen.findByText('Aucune révision')).toBeTruthy()
		})

		it('lists revisions from the API and restores one', async () => {
			const user = userEvent.setup()
			const current = { ...DEV, revision: 2 }
			const fetchMock = await open(
				{ agentId: 'a-dev', tab: 'rev' },
				{
					'GET /api/v1/team/agents/a-dev/revisions': {
						items: [
							{
								revision: 2,
								changed: 'modèle',
								author: 'Baptiste',
								created_at: new Date().toISOString(),
							},
							{
								revision: 1,
								changed: 'création',
								author: 'Nathael',
								created_at: '2026-11-01T00:00:00Z',
							},
						],
					},
					'POST /api/v1/team/agents/a-dev/revisions/1/restore': {
						...current,
						revision: 3,
					},
				},
				current,
			)
			expect(await screen.findByText('Modifié : modèle')).toBeTruthy()
			expect(screen.getByText(/Baptiste · à l'instant/)).toBeTruthy()
			expect(screen.getByText('Actuelle')).toBeTruthy()
			await user.click(
				screen.getByRole('button', { name: 'Restaurer la révision 1' }),
			)
			expect(
				await screen.findByText('Révision 1 restaurée (révision 3 créée)'),
			).toBeTruthy()
			expect(patches(fetchMock, 'POST')[0]?.path).toBe(
				'/api/v1/team/agents/a-dev/revisions/1/restore',
			)
		})

		it('shows an error when revisions fail to load', async () => {
			await open(
				{ agentId: 'a-dev', tab: 'rev' },
				{
					'GET /api/v1/team/agents/a-dev/revisions': {
						status: 500,
						body: { code: 'internal', message: 'boom', status: 500 },
					},
				},
			)
			expect(
				await screen.findByText('Impossible de charger les révisions.'),
			).toBeTruthy()
		})
	})

	describe('runtime', () => {
		it('patches identity, role, model and hierarchy', async () => {
			const user = userEvent.setup()
			const fetchMock = await open({ agentId: 'a-dev', tab: 'runtime' })
			await user.clear(screen.getByLabelText('Nom'))
			await user.type(screen.getByLabelText('Nom'), 'Dev 2')
			expect(screen.getByLabelText('Description').tagName).toBe('TEXTAREA')
			await user.clear(screen.getByLabelText('Description'))
			await user.type(screen.getByLabelText('Description'), 'Nouvelle')
			await pickOption(screen.getByLabelText('Rôle'), 'DevOps')
			await chooseModel(user, 'Modèle', PERSO, 'Claude Haiku 5.5')
			await pickOption(screen.getByLabelText('Rapporte à'), 'a-legal')
			await user.click(screen.getByRole('button', { name: 'Enregistrer' }))
			expect(await screen.findByText(/Enregistré · révision 2/)).toBeTruthy()
			expect(patches(fetchMock)[0]?.body).toMatchObject({
				name: 'Dev 2',
				description: 'Nouvelle',
				role: 'DevOps',
				model: 'claude-haiku-5-5',
				reports_to: 'a-legal',
				change_summary:
					'nom, description, rôle, hiérarchie, modèle, fournisseur',
			})
		})

		it('keeps the provider chosen with the model', async () => {
			const user = userEvent.setup()
			const fetchMock = await open({ agentId: 'a-dev', tab: 'runtime' })
			expect(await screen.findByText(/^Fournisseur à choisir/)).toBeTruthy()
			await chooseModel(user, 'Modèle', PERSO, 'Claude Haiku 5.5')
			expect(screen.queryByText(/^Fournisseur à choisir/)).toBeNull()
			expect(screen.getByText(PERSO)).toBeTruthy()
			expect(
				screen.getByRole('button', {
					name: 'Modèle : Claude Haiku 5.5, Perso',
				}),
			).toBeTruthy()
			await user.click(screen.getByRole('button', { name: 'Enregistrer' }))
			await waitFor(() => expect(patches(fetchMock)).toHaveLength(1))
			expect(patches(fetchMock)[0]?.body).toMatchObject({
				model: 'claude-haiku-5-5',
				config: { providerKey: 'claude-perso' },
			})
		})

		it('keeps a fallback model from another provider', async () => {
			const user = userEvent.setup()
			const fetchMock = await open(
				{ agentId: 'a-dev', tab: 'runtime' },
				{
					'GET /api/v1/providers': {
						providers: [
							{
								kind: 'openai',
								strategy: 'priority',
								keys: [keyResponse('openai', { id: 'gpt', label: 'Équipe' })],
							},
						],
					},
				},
				{
					...DEV,
					model: 'claude-haiku-5-5',
					config: { providerKey: 'claude-perso' },
				},
			)
			expect(screen.getByText(/Sans repli, la tâche échoue/)).toBeTruthy()
			await chooseModel(
				user,
				'Modèle de repli',
				'Équipe · OpenAI (organisation)',
				'GPT-6 Mini',
			)
			expect(
				screen.getByRole('button', {
					name: 'Modèle de repli : GPT-6 Mini, Équipe',
				}),
			).toBeTruthy()
			await user.click(screen.getByRole('button', { name: 'Enregistrer' }))
			await waitFor(() => expect(patches(fetchMock)).toHaveLength(1))
			expect(patches(fetchMock)[0]?.body).toMatchObject({
				config: {
					providerKey: 'claude-perso',
					fallbackProviderKey: 'gpt',
					fallbackModel: 'gpt-6-mini',
				},
			})
		})

		it('offers the other models of the same provider as a fallback', async () => {
			const user = userEvent.setup()
			const fetchMock = await open(
				{ agentId: 'a-dev', tab: 'runtime' },
				{},
				{
					...DEV,
					model: 'claude-haiku-5-5',
					config: { providerKey: 'claude-perso' },
				},
			)
			await user.click(
				await screen.findByRole('button', { name: 'Modèle de repli : Aucun' }),
			)
			await screen.findByRole('option', { name: 'Claude Sonnet 5.5' })
			expect(
				screen.queryByRole('option', { name: 'Claude Haiku 5.5' }),
			).toBeNull()
			await user.click(
				screen.getByRole('option', { name: 'Claude Sonnet 5.5' }),
			)
			expect(screen.getByText(/^Même fournisseur/)).toBeTruthy()

			await chooseModel(user, 'Modèle', PERSO, 'Claude Sonnet 5.5')
			expect(
				screen.getByRole('button', { name: 'Modèle de repli : Aucun' }),
			).toBeTruthy()

			await chooseModel(user, 'Modèle de repli', PERSO, 'Claude Haiku 5.5')
			await user.click(screen.getByRole('button', { name: 'Enregistrer' }))
			await waitFor(() => expect(patches(fetchMock)).toHaveLength(1))
			expect(patches(fetchMock)[0]?.body).toMatchObject({
				model: 'claude-sonnet-5-5',
				config: {
					providerKey: 'claude-perso',
					fallbackProviderKey: 'claude-perso',
					fallbackModel: 'claude-haiku-5-5',
				},
			})
		})

		it('gives the fallback its own effort, dropped with the fallback', async () => {
			const user = userEvent.setup()
			const fetchMock = await open(
				{ agentId: 'a-dev', tab: 'runtime' },
				{},
				{
					...DEV,
					model: 'claude-haiku-5-5',
					config: { providerKey: 'claude-perso', effort: 'Moyen' },
				},
			)
			const chooseWithEffort = async () => {
				await user.click(
					await screen.findByRole('button', {
						name: 'Modèle de repli : Aucun',
					}),
				)
				await user.click(
					await screen.findByRole('option', { name: 'Claude Sonnet 5.5' }),
				)
				await user.click(screen.getByRole('radio', { name: 'Élevé' }))
				await user.keyboard('{Escape}')
			}
			await chooseWithEffort()
			await user.click(
				screen.getByRole('button', {
					name: /^Modèle de repli : Claude Sonnet 5\.5.*Élevé$/,
				}),
			)
			await user.click(
				screen.getByRole('button', { name: 'Retirer le modèle de repli' }),
			)
			await chooseWithEffort()
			await user.click(screen.getByRole('button', { name: 'Enregistrer' }))
			await waitFor(() => expect(patches(fetchMock)).toHaveLength(1))
			expect(patches(fetchMock)[0]?.body).toMatchObject({
				config: {
					effort: 'Moyen',
					fallbackModel: 'claude-sonnet-5-5',
					fallbackEffort: 'Élevé',
				},
			})
		})

		it("says when the kept provider is someone else's", async () => {
			await open(
				{ agentId: 'a-dev', tab: 'runtime' },
				{},
				{ ...DEV, config: { providerKey: 'gone' } },
			)
			expect(
				await screen.findByText(
					"Fournisseur d'une autre personne, ou supprimé",
				),
			).toBeTruthy()
		})

		it('leaves the adapter to the model', async () => {
			await open(
				{ agentId: 'a-dev', tab: 'runtime' },
				{},
				{ ...DEV, model: 'gpt-6-mini' },
			)
			expect(screen.queryByLabelText('Adaptateur')).toBeNull()
			expect(
				screen
					.getByRole('link', { name: 'Gérer les fournisseurs' })
					.getAttribute('href'),
			).toBe('/settings/providers')
			cleanup()
			await open({ agentId: 'a-dev' }, {}, { ...DEV, model: 'gpt-6-mini' })
			expect(await screen.findByText('Codex')).toBeTruthy()
		})

		it('keeps showing a current model no provider lists', async () => {
			await open({ agentId: 'a-dev', tab: 'runtime' })
			expect(screen.getByLabelText('Modèle : Claude Sonnet 5.5')).toBeTruthy()
		})

		it('moves an agent back to the direction with a null parent', async () => {
			const user = userEvent.setup()
			const fetchMock = await open({ agentId: 'a-dev', tab: 'runtime' })
			await pickOption(screen.getByLabelText('Rapporte à'), 'Aucun (direction)')
			await user.click(screen.getByRole('button', { name: 'Enregistrer' }))
			await waitFor(() => expect(patches(fetchMock)).toHaveLength(1))
			expect(patches(fetchMock)[0]?.body).toEqual({
				reports_to: null,
				change_summary: 'hiérarchie',
			})
		})

		it('explains a hierarchy cycle rejected by the API', async () => {
			const user = userEvent.setup()
			await open(
				{ agentId: 'a-chief', tab: 'runtime' },
				{
					...teamRoutes(teamAgent('a-chief', 'Chief of Staff')),
					'PATCH /api/v1/team/agents/a-chief': {
						status: 422,
						body: { code: 'cycle', message: 'cycle', status: 422 },
					},
				},
				teamAgent('a-chief', 'Chief of Staff'),
			)
			await pickOption(screen.getByLabelText('Rapporte à'), 'a-dev')
			await user.click(screen.getByRole('button', { name: 'Enregistrer' }))
			expect(await screen.findByText(/ne peut pas dépendre/)).toBeTruthy()
			expect(screen.getByText('Modifications non enregistrées')).toBeTruthy()
		})

		it('stores runtime settings in the agent config', async () => {
			const user = userEvent.setup()
			const fetchMock = await open({ agentId: 'a-dev', tab: 'runtime' })
			expect(
				screen.queryByRole('button', { name: 'Lancer le test' }),
			).toBeNull()
			await user.click(screen.getByLabelText(/^Modèle :/))
			await user.click(await screen.findByRole('radio', { name: 'Élevé' }))
			await user.keyboard('{Escape}')
			await user.click(screen.getByRole('switch', { name: 'Activer Chrome' }))
			await user.click(screen.getByRole('button', { name: 'Enregistrer' }))
			expect(
				await screen.findByText('Enregistré · révision 2 créée'),
			).toBeTruthy()
			const [patch] = patches(fetchMock)
			expect(patch?.body.change_summary).toBe('effort de réflexion, Chrome')
			expect(patch?.body.config).toMatchObject({
				effort: 'Élevé',
				chrome: true,
			})
			expect(patch?.body).not.toHaveProperty('name')
		})

		it('pins the agent to a runner in its config', async () => {
			const user = userEvent.setup()
			const fetchMock = await open(
				{ agentId: 'a-dev', tab: 'runtime' },
				{},
				{ ...DEV, config: { legacy: 1 } },
			)
			expect(fieldValue(screen.getByLabelText('Runner'))).toBe('')
			await pickOption(screen.getByLabelText('Runner'), 'poste')
			await user.click(screen.getByRole('button', { name: 'Enregistrer' }))
			await waitFor(() => expect(patches(fetchMock)).toHaveLength(1))
			expect(patches(fetchMock)[0]?.body).toMatchObject({
				config: { legacy: 1, runner_id: 'poste' },
				change_summary: 'runner',
			})
			expect(
				screen
					.getByRole('link', { name: 'Voir les runners' })
					.getAttribute('href'),
			).toBe('/runners')
		})

		it('removes the runner setting for automatic', async () => {
			const user = userEvent.setup()
			const fetchMock = await open(
				{ agentId: 'a-dev', tab: 'runtime' },
				{},
				{ ...DEV, config: { runner_id: 'vieux' } },
			)
			expect(fieldValue(screen.getByLabelText('Runner'))).toBe('vieux')
			expect(await optionLabels(screen.getByLabelText('Runner'))).toEqual([
				'Automatique (le seul runner en ligne)',
				'vieux · jamais annoncé',
				'Poste (poste) · en ligne',
			])
			await pickOption(
				screen.getByLabelText('Runner'),
				'Automatique (le seul runner en ligne)',
			)
			await user.click(screen.getByRole('button', { name: 'Enregistrer' }))
			await waitFor(() => expect(patches(fetchMock)).toHaveLength(1))
			const config = patches(fetchMock)[0]?.body.config
			expect(config).not.toHaveProperty('runner_id')
			expect(config).toMatchObject({ effort: 'Auto' })
		})

		it('explains each setting and says when it is not applied yet', async () => {
			await open({ agentId: 'a-dev', tab: 'runtime' })
			expect(screen.getByText('Affiché partout dans Matos.')).toBeTruthy()
			expect(screen.getByText(/^Ce que fait l'agent/)).toBeTruthy()
			expect(screen.getByText(/^Affiché à droite du nom/)).toBeTruthy()
			expect(screen.getByText(/^Son métier/)).toBeTruthy()
			expect(screen.getByText(/^Responsable qui peut/)).toBeTruthy()
			expect(screen.getByText(/^Programme qui pilote l'agent/)).toBeTruthy()
			expect(screen.getByText(/^Donne à l'agent un navigateur/)).toBeTruthy()
			expect(screen.getByText(/^L'agent agit sans demander/)).toBeTruthy()
			expect(screen.getByText(/^Nombre de réponses du modèle/)).toBeTruthy()
			expect(screen.getByText(/ne les appliquent pas encore/)).toBeTruthy()
		})

		it('reads runtime settings from the agent config', async () => {
			await open(
				{ agentId: 'a-dev', tab: 'runtime' },
				{},
				{ ...DEV, config: { effort: 'Moyen', chrome: 'oui' } },
			)
			expect(screen.getByLabelText(/^Modèle : .*Moyen$/)).toBeTruthy()
			expect(
				screen
					.getByRole('switch', { name: 'Activer Chrome' })
					.getAttribute('aria-checked'),
			).toBe('false')
		})
	})

	describe('autonomy', () => {
		const adminToken = () => {
			const b64 = (text: string) =>
				btoa(text).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '')
			return `${b64('{"alg":"none"}')}.${b64(
				JSON.stringify({ realm_access: { roles: [ADMIN_ROLE] } }),
			)}.sig`
		}

		it('saves the autonomy into config.autonomy for an admin', async () => {
			const fetchMock = await open({ agentId: 'a-dev', tab: 'perms' })
			setAuth({ accessToken: adminToken(), isAuthenticated: true })
			expect(await screen.findByLabelText('Autonomie')).toBeTruthy()
			expect(fieldValue(screen.getByLabelText('Autonomie'))).toBe('auto')
			expect(await optionLabels(screen.getByLabelText('Autonomie'))).toEqual([
				'Lecture seule',
				'Sur validation',
				'Autonome',
			])
			await pickOption(screen.getByLabelText('Autonomie'), 'Sur validation')
			expect(screen.getByText(/attend l'approbation d'un humain/)).toBeTruthy()
			await userEvent
				.setup()
				.click(screen.getByRole('button', { name: 'Enregistrer' }))
			await waitFor(() => expect(patches(fetchMock)).toHaveLength(1))
			expect(patches(fetchMock)[0]?.body).toMatchObject({
				config: { autonomy: 'ask' },
				change_summary: 'autonomie',
			})
		})

		it('reads the autonomy from the agent config', async () => {
			setAuth({ accessToken: adminToken(), isAuthenticated: true })
			await open(
				{ agentId: 'a-dev', tab: 'perms' },
				{},
				{ ...DEV, config: { autonomy: 'read_only' } },
			)
			setAuth({ accessToken: adminToken(), isAuthenticated: true })
			expect(fieldValue(await screen.findByLabelText('Autonomie'))).toBe(
				'read_only',
			)
		})

		it('is hidden for a non-admin', async () => {
			await open({ agentId: 'a-dev', tab: 'perms' })
			expect(
				screen.getByRole('switch', { name: 'Créer des agents' }),
			).toBeTruthy()
			expect(screen.queryByLabelText('Autonomie')).toBeNull()
		})
	})

	it('permissions tab saves into the config', async () => {
		const user = userEvent.setup()
		const fetchMock = await open({ agentId: 'a-dev', tab: 'perms' })
		await user.click(screen.getByRole('switch', { name: 'Créer des agents' }))
		await user.click(screen.getByRole('button', { name: 'Enregistrer' }))
		await waitFor(() => expect(patches(fetchMock)).toHaveLength(1))
		expect(patches(fetchMock)[0]?.body).toMatchObject({
			config: { pCreate: true },
			change_summary: 'droit de créer des agents',
		})
	})

	it('web access is off until it is switched on', async () => {
		const user = userEvent.setup()
		const fetchMock = await open({ agentId: 'a-dev', tab: 'perms' })
		const access = screen.getByRole('switch', { name: 'Accès web' })
		expect(access.getAttribute('aria-checked')).toBe('false')
		await user.click(access)
		await user.click(screen.getByRole('button', { name: 'Enregistrer' }))
		await waitFor(() => expect(patches(fetchMock)).toHaveLength(1))
		expect(patches(fetchMock)[0]?.body).toMatchObject({
			config: { webAccess: true },
			change_summary: 'accès web',
		})
	})

	describe('skills', () => {
		const CATALOG = {
			'GET /api/v1/skills': {
				items: [skill('ui-ux'), skill('humanizer'), skill('fix')],
			},
		}

		it('picks several skills of the organization and saves them once', async () => {
			const user = userEvent.setup()
			const fetchMock = await open(
				{ agentId: 'a-dev', tab: 'skills' },
				CATALOG,
				{ ...DEV, skills: ['humanizer'] },
			)
			expect(
				(
					await screen.findByRole('checkbox', { name: /humanizer/ })
				).getAttribute('aria-checked'),
			).toBe('true')
			await user.click(screen.getByRole('checkbox', { name: /ui-ux/ }))
			await user.click(screen.getByRole('checkbox', { name: /fix/ }))
			await user.click(screen.getByRole('checkbox', { name: /humanizer/ }))
			expect(patches(fetchMock)).toEqual([])
			await user.click(screen.getByRole('button', { name: 'Enregistrer' }))
			expect(await screen.findByText('Compétences enregistrées')).toBeTruthy()
			expect(patches(fetchMock).map((call) => call.body)).toEqual([
				{ skills: ['ui-ux', 'fix'], change_summary: 'compétences' },
			])
		})

		it('searches the skills by name without losing the selection', async () => {
			const user = userEvent.setup()
			const fetchMock = await open(
				{ agentId: 'a-dev', tab: 'skills' },
				CATALOG,
				{ ...DEV, skills: [] },
			)
			await user.click(await screen.findByRole('checkbox', { name: /ui-ux/ }))
			const search = screen.getByRole('searchbox', {
				name: 'Rechercher une compétence',
			})
			await user.type(search, 'HUMAN')
			expect(
				screen.getAllByRole('checkbox').map((box) => box.textContent),
			).toHaveLength(1)
			await user.click(screen.getByRole('checkbox', { name: /humanizer/ }))
			await user.clear(search)
			await user.type(search, 'zzz')
			expect(screen.queryByRole('checkbox')).toBeNull()
			expect(
				screen.getByText('Aucune compétence ne correspond à « zzz ».'),
			).toBeTruthy()
			await user.click(screen.getByRole('button', { name: 'Enregistrer' }))
			await waitFor(() => expect(patches(fetchMock)).toHaveLength(1))
			expect(patches(fetchMock)[0]?.body.skills).toEqual(['ui-ux', 'humanizer'])
		})

		it('cancels a selection without calling the API', async () => {
			const user = userEvent.setup()
			const fetchMock = await open({ agentId: 'a-dev', tab: 'skills' }, CATALOG)
			const box = await screen.findByRole('checkbox', { name: /ui-ux/ })
			await user.click(box)
			await user.click(screen.getByRole('button', { name: 'Annuler' }))
			expect(box.getAttribute('aria-checked')).toBe('false')
			expect(patches(fetchMock)).toEqual([])
		})

		it('never accepts a typed name, and lets go of an unknown skill', async () => {
			const user = userEvent.setup()
			const fetchMock = await open(
				{ agentId: 'a-dev', tab: 'skills' },
				CATALOG,
				{ ...DEV, skills: ['ggg'] },
			)
			const unknown = await screen.findByRole('checkbox', { name: /ggg/ })
			expect(screen.getByText("Absente de l'organisation")).toBeTruthy()
			expect(screen.queryByRole('textbox')).toBeNull()
			await user.click(unknown)
			await user.click(screen.getByRole('button', { name: 'Enregistrer' }))
			await waitFor(() => expect(patches(fetchMock)).toHaveLength(1))
			expect(patches(fetchMock)[0]?.body.skills).toEqual([])
		})

		it('sends to the skills page when the organization has none', async () => {
			await open(
				{ agentId: 'a-dev', tab: 'skills' },
				{ 'GET /api/v1/skills': { items: [] } },
			)
			expect(
				(
					await screen.findByRole('link', { name: 'Créer une compétence' })
				).getAttribute('href'),
			).toBe('/skills')
		})

		it('says when the skills cannot be loaded', async () => {
			await open(
				{ agentId: 'a-dev', tab: 'skills' },
				{
					'GET /api/v1/skills': {
						status: 500,
						body: { code: 'boom', message: 'boom', status: 500 },
					},
				},
			)
			expect(
				await screen.findByText('Impossible de charger les compétences.'),
			).toBeTruthy()
		})
	})

	it('sources: shows an empty state when no source targets the agent', async () => {
		await open(
			{ agentId: 'a-legal', tab: 'sources' },
			{
				'GET /api/v1/sources': {
					items: [source('s-other', { default_agent_id: 'a-dev' })],
				},
			},
			LEGAL,
		)
		expect(await screen.findByText('Aucune source branchée')).toBeTruthy()
	})

	it('sources: lists the sources whose default agent is this agent', async () => {
		await open(
			{ agentId: 'a-legal', tab: 'sources' },
			{
				'GET /api/v1/sources': {
					items: [
						source('s-dns', {
							name: 'Sous-domaines',
							default_agent_id: 'a-legal',
							events_last_24h: 7,
						}),
						source('s-other', { name: 'Autre', default_agent_id: 'a-dev' }),
					],
				},
			},
			LEGAL,
		)
		const link = await screen.findByRole('link', { name: 'Sous-domaines' })
		expect(link.getAttribute('href')).toBe('/sources/s-dns')
		expect(screen.getByText('7 / 24 h')).toBeTruthy()
		expect(screen.queryByRole('link', { name: 'Autre' })).toBeNull()
	})

	describe('delegation', () => {
		it('shows the parent and the sub-agents from reports_to', async () => {
			await open(
				{ agentId: 'a-legal', tab: 'team' },
				{
					'GET /api/v1/cards': {
						items: [
							card('c0ffee00-0000-4000-8000-000000000002', {
								assignee_agent_id: 'a-registre',
							}),
						],
					},
				},
				LEGAL,
			)
			expect(
				(await screen.findAllByRole('link', { name: /Registre/ })).length,
			).toBeGreaterThan(0)
			expect(
				screen.getAllByRole('link', { name: /Chief of Staff/ }).length,
			).toBeGreaterThan(0)
			expect(await screen.findByText('1 ouverte')).toBeTruthy()
			expect(screen.getByText(/n'hérite d'aucun connecteur/)).toBeTruthy()
		})

		it('removes a sub-agent back to the parent of this agent', async () => {
			const user = userEvent.setup()
			const fetchMock = await open(
				{ agentId: 'a-legal', tab: 'team' },
				{ 'PATCH /api/v1/team/agents/a-registre': REGISTRE },
				LEGAL,
			)
			await user.click(
				await screen.findByRole('button', { name: /Retirer Registre/ }),
			)
			await waitFor(() => expect(patches(fetchMock)).toHaveLength(1))
			expect(patches(fetchMock)[0]).toEqual({
				path: '/api/v1/team/agents/a-registre',
				body: { reports_to: 'a-chief', change_summary: 'hiérarchie' },
			})
		})

		it('adds a sub-agent but never offers self or ancestors', async () => {
			const user = userEvent.setup()
			const fetchMock = await open(
				{ agentId: 'a-legal', tab: 'team' },
				{ 'PATCH /api/v1/team/agents/a-dev': DEV },
				LEGAL,
			)
			const select = await screen.findByLabelText('Agent à ajouter')
			const names = await optionLabels(select)
			expect(names).not.toContain('Veille légale (Sous-domaines)')
			expect(names).not.toContain('Chief of Staff')
			await pickOption(select, 'a-dev')
			await user.click(screen.getByRole('button', { name: 'Ajouter' }))
			await waitFor(() => expect(patches(fetchMock)).toHaveLength(1))
			expect(patches(fetchMock)[0]).toEqual({
				path: '/api/v1/team/agents/a-dev',
				body: { reports_to: 'a-legal', change_summary: 'hiérarchie' },
			})
		})

		it('reports a cycle refused by the API', async () => {
			const user = userEvent.setup()
			await open(
				{ agentId: 'a-legal', tab: 'team' },
				{
					'PATCH /api/v1/team/agents/a-dev': {
						status: 422,
						body: { code: 'cycle', message: 'cycle', status: 422 },
					},
				},
				LEGAL,
			)
			await pickOption(await screen.findByLabelText('Agent à ajouter'), 'a-dev')
			await user.click(screen.getByRole('button', { name: 'Ajouter' }))
			expect(await screen.findByText(/ne peut pas dépendre/)).toBeTruthy()
		})

		it('lists delegated sub-tasks from the cards', async () => {
			const parentCard = card('c0ffee00-0000-4000-8000-000000000003', {
				assignee_agent_id: 'a-legal',
			})
			await open(
				{ agentId: 'a-legal', tab: 'team' },
				{
					'GET /api/v1/cards': {
						items: [
							parentCard,
							card('c0ffee00-0000-4000-8000-000000000004', {
								title: 'Sous-tâche registre',
								parent_id: parentCard.id,
								assignee_agent_id: 'a-registre',
							}),
						],
					},
				},
				LEGAL,
			)
			expect(await screen.findByText('Sous-tâche registre')).toBeTruthy()
			expect(screen.getByText('Parent c0ffee00')).toBeTruthy()
		})

		it('rules form saves into the config', async () => {
			const user = userEvent.setup()
			const fetchMock = await open({ agentId: 'a-dev', tab: 'team' })
			await user.click(screen.getByRole('switch', { name: 'Peut déléguer' }))
			await pickOption(screen.getByLabelText('Profondeur maximale'), '3')
			await user.click(screen.getByRole('button', { name: 'Enregistrer' }))
			await waitFor(() => expect(patches(fetchMock)).toHaveLength(1))
			expect(patches(fetchMock)[0]?.body).toMatchObject({
				config: { canDeleg: true, dDepth: '3' },
				change_summary: 'droit de déléguer, profondeur de délégation',
			})
		})
	})

	describe('connectors', () => {
		const connector = (
			slug: string,
			name: string,
			connected: boolean,
		): Schemas.McpConnectorResponse => ({
			id: slug,
			slug,
			name,
			url: `https://${slug}.example.com/mcp`,
			resource: `https://${slug}.example.com/mcp`,
			issuer: `https://${slug}.example.com`,
			scopes: [],
			archived: false,
			connected,
			expires_at: null,
			created_by: 'u',
			created_at: '2026-11-01T00:00:00Z',
			updated_at: '2026-11-01T00:00:00Z',
		})
		const MCP = {
			'GET /api/v1/mcp-connectors': {
				items: [
					connector('mestier', 'Mestier', true),
					connector('slack', 'Slack', false),
				],
			},
		}

		it('is deny by default and grants through the API', async () => {
			const user = userEvent.setup()
			const fetchMock = await open({ agentId: 'a-dev', tab: 'connectors' }, MCP)
			const mestier = await screen.findByRole('switch', {
				name: 'Autoriser Mestier',
			})
			expect(mestier.getAttribute('aria-checked')).toBe('false')
			await user.click(mestier)
			expect(await screen.findByText('Dev peut utiliser Mestier')).toBeTruthy()
			expect(patches(fetchMock)[0]?.body).toEqual({
				connector_grants: ['mestier'],
				change_summary: 'connecteurs',
			})
		})

		it('shows and revokes existing grants by slug', async () => {
			const user = userEvent.setup()
			const granted = teamAgent('a-dev', 'Dev (cycle autonome)', {
				connector_grants: ['mestier'],
			})
			const fetchMock = await open(
				{ agentId: 'a-dev', tab: 'connectors' },
				MCP,
				granted,
			)
			const toggle = await screen.findByRole('switch', {
				name: 'Autoriser Mestier',
			})
			expect(toggle.getAttribute('aria-checked')).toBe('true')
			await user.click(toggle)
			expect(await screen.findByText('Accès retiré à Dev')).toBeTruthy()
			expect(patches(fetchMock)[0]?.body).toEqual({
				connector_grants: [],
				change_summary: 'connecteurs',
			})
		})

		it('flags a connector the user is not connected to', async () => {
			const user = userEvent.setup()
			const fetchMock = await open({ agentId: 'a-dev', tab: 'connectors' }, MCP)
			await user.click(
				await screen.findByRole('switch', { name: 'Autoriser Slack' }),
			)
			expect(await screen.findByText('Dev peut utiliser Slack')).toBeTruthy()
			expect(patches(fetchMock)[0]?.body).toEqual({
				connector_grants: ['slack'],
				change_summary: 'connecteurs',
			})
			expect(screen.getAllByText('Non connecté').length).toBeGreaterThan(0)
			expect(screen.getByLabelText('Compte GitHub utilisé')).toBeTruthy()
		})

		it('shows an empty state without connectors', async () => {
			await open(
				{ agentId: 'a-dev', tab: 'connectors' },
				{ 'GET /api/v1/mcp-connectors': { items: [] } },
			)
			expect(await screen.findByText('Aucun connecteur')).toBeTruthy()
		})
	})

	it('has no fake keys or secrets tabs', async () => {
		await open({ agentId: 'a-dev', tab: 'keys' })
		expect(screen.queryByRole('link', { name: /Clés API/ })).toBeNull()
		expect(screen.queryByRole('link', { name: /Secrets/ })).toBeNull()
		expect(screen.queryByRole('button', { name: 'Créer une clé' })).toBeNull()
	})
})
