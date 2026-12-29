import { screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { renderAtPath } from '#/components/layout/test-router'
import { AgentTeamPage } from '#/domain/agent-team/feature/agent-team-page'
import { OrgChartPage } from '#/domain/agent-team/feature/org-chart-page'
import { clearAuth } from '#/store/auth.store'
import { TEMPLATES } from '#/test-utils/agent-templates'
import { mockApi, withQueryClient } from '#/test-utils/api-mock'
import { HARNESS_ROUTES } from '#/test-utils/harnesses'
import { DEV, TEAM, teamAgent } from '#/test-utils/team-agents'

const EXTRA = [
	'/agents',
	'/agents/organigramme',
	'/agents/nouveau',
	'/agents/$agentId/{-$tab}',
]

const LIST = { 'GET /api/v1/team/agents': { items: TEAM } }

describe('team list and org chart', () => {
	afterEach(() => {
		vi.unstubAllGlobals()
		clearAuth()
	})

	it('lists the team as cards with tabs, the org chart and recruit links', async () => {
		mockApi({
			...LIST,
			'GET /api/v1/analytics/costs/agents': {
				from: '2026-12-06T00:00:00Z',
				to: '2026-12-20T00:00:00Z',
				rows: [
					{
						agent_id: 'a-chief',
						name: 'Chief of Staff',
						runs: 31,
						cost_micros: 1_100_000,
						input_tokens: 0,
						output_tokens: 0,
					},
				],
				total: { cost_micros: 1_100_000, input_tokens: 0, output_tokens: 0 },
			},
		})
		await renderAtPath(withQueryClient(<AgentTeamPage />), '/agents', EXTRA)
		expect(await screen.findByRole('heading', { name: 'Agents' })).toBeTruthy()
		const nav = screen.getByRole('navigation', { name: 'Sections des agents' })
		expect(
			within(nav)
				.getByRole('link', { name: 'Tous' })
				.getAttribute('aria-current'),
		).toBe('page')
		expect(within(nav).getByRole('link', { name: 'Archivés' })).toBeTruthy()
		expect(
			screen.getByRole('link', { name: 'Organigramme' }).getAttribute('href'),
		).toBe('/agents/organigramme')
		const chief = await screen.findByRole('article', { name: 'Chief of Staff' })
		const recruit = screen.getAllByRole('link', { name: /Recruter un agent/ })
		expect(recruit).toHaveLength(2)
		for (const link of recruit) {
			expect(link.getAttribute('href')).toBe('/agents/nouveau')
		}
		expect(
			within(chief)
				.getByRole('link', { name: 'Chief of Staff' })
				.getAttribute('href'),
		).toBe('/agents/a-chief')
		expect(within(chief).getByText('CEO')).toBeTruthy()
		expect(within(chief).getByText('Claude Sonnet 5.5')).toBeTruthy()
		expect(await within(chief).findByText('31 exécutions · 14 j')).toBeTruthy()
		expect(within(chief).getByText('1,10 $')).toBeTruthy()
		const legal = screen.getByRole('article', {
			name: 'Veille légale (Sous-domaines)',
		})
		expect(within(legal).getByText('0 exécution · 14 j')).toBeTruthy()
		expect(screen.getAllByText('Au travail')).toHaveLength(1)
		expect(screen.getAllByText('Disponible')).toHaveLength(3)
	})

	it('marks the Généraliste with a badge', async () => {
		mockApi({
			'GET /api/v1/team/agents': {
				items: [
					...TEAM,
					teamAgent('a-generalist', 'Généraliste', {
						generalist: true,
						model: '',
						role: '',
					}),
				],
			},
		})
		await renderAtPath(withQueryClient(<AgentTeamPage />), '/agents', EXTRA)
		const generalist = await screen.findByRole('article', {
			name: 'Généraliste',
		})
		const profile = within(generalist).getByRole('list', { name: 'Profil' })
		expect(within(profile).getByText('Généraliste')).toBeTruthy()
		const chief = screen.getByRole('article', { name: 'Chief of Staff' })
		expect(
			within(within(chief).getByRole('list', { name: 'Profil' })).queryByText(
				'Généraliste',
			),
		).toBeNull()
	})

	it('says when the activity of the agents is unavailable', async () => {
		mockApi(LIST)
		await renderAtPath(withQueryClient(<AgentTeamPage />), '/agents', EXTRA)
		expect(
			await screen.findAllByText('Activité sur 14 j indisponible'),
		).toHaveLength(4)
	})

	it('shows a loading state, then an error state', async () => {
		mockApi({
			'GET /api/v1/team/agents': {
				status: 500,
				body: { code: 'internal', message: 'boom', status: 500 },
			},
		})
		await renderAtPath(withQueryClient(<AgentTeamPage />), '/agents', EXTRA)
		expect(screen.getByText('Chargement…')).toBeTruthy()
		expect(
			await screen.findByText('Impossible de charger les agents.'),
		).toBeTruthy()
	})

	it('shows the empty state when the team is empty', async () => {
		mockApi({ 'GET /api/v1/team/agents': { items: [] } })
		await renderAtPath(withQueryClient(<AgentTeamPage />), '/agents', EXTRA)
		expect(await screen.findByText('Aucun agent')).toBeTruthy()
		expect(
			screen
				.getByRole('link', { name: 'Recruter un premier agent' })
				.getAttribute('href'),
		).toBe('/agents/nouveau')
	})

	it.each([
		['actifs', 'Aucun agent au travail'],
		['pause', 'Aucun agent en pause'],
		['erreur', 'Aucun agent en erreur'],
		['archives', 'Aucun agent archivé'],
	] as const)('names what is missing on the %s tab', async (filter, title) => {
		mockApi({ 'GET /api/v1/team/agents': { items: [] } })
		await renderAtPath(
			withQueryClient(<AgentTeamPage filter={filter} />),
			'/agents',
			EXTRA,
		)
		expect(await screen.findByText(title)).toBeTruthy()
		expect(
			screen.queryByRole('link', { name: 'Recruter un premier agent' }),
		).toBeNull()
	})

	it('keeps a single way to recruit in the header', async () => {
		mockApi(LIST)
		await renderAtPath(withQueryClient(<AgentTeamPage />), '/agents', EXTRA)
		await screen.findByRole('article', { name: 'Chief of Staff' })
		expect(
			screen.queryByRole('button', { name: /template|gabarit/i }),
		).toBeNull()
	})

	it('warns on the agents without a provider', async () => {
		mockApi({
			'GET /api/v1/team/agents': {
				items: [
					teamAgent('a-claude', 'Claude', { model: 'claude-sonnet-5-5' }),
					teamAgent('a-codex', 'Codex', {
						model: 'gpt-6-sol',
						config: { providerKey: 'key-openai' },
					}),
				],
			},
			...HARNESS_ROUTES,
		})
		await renderAtPath(withQueryClient(<AgentTeamPage />), '/agents', EXTRA)
		const claude = await screen.findByRole('article', { name: 'Claude' })
		const badge = await within(claude).findByRole('link', {
			name: 'Fournisseur LLM manquant',
		})
		expect(badge.getAttribute('href')).toBe('/agents/a-claude/runtime')
		expect(
			within(screen.getByRole('article', { name: 'Codex' })).queryByRole(
				'link',
				{ name: 'Fournisseur LLM manquant' },
			),
		).toBeNull()
	})

	it('proposes the catalog when no agent is usable', async () => {
		const fetchMock = mockApi({
			'GET /api/v1/team/agents': {
				items: [teamAgent('a-paused', 'En pause', { paused: true })],
			},
			'GET /api/v1/team/agent-templates': TEMPLATES,
		})
		await renderAtPath(withQueryClient(<AgentTeamPage />), '/agents', EXTRA)
		expect(
			await screen.findByRole('heading', { name: "Partir d'un template" }),
		).toBeTruthy()
		const list = await screen.findByRole('list', { name: "Templates d'agent" })
		expect(
			within(list).getByRole('link', { name: 'Sécurité' }).getAttribute('href'),
		).toBe('/agents/nouveau?gabarit=securite')
		expect(
			fetchMock.mock.calls.some(([url]) =>
				String(url).endsWith('/api/v1/team/agent-templates'),
			),
		).toBe(true)
	})

	it('does not load the catalog while the team has a usable agent', async () => {
		const fetchMock = mockApi(LIST)
		await renderAtPath(withQueryClient(<AgentTeamPage />), '/agents', EXTRA)
		await screen.findByRole('article', { name: 'Chief of Staff' })
		expect(
			fetchMock.mock.calls.some(([url]) =>
				String(url).endsWith('/api/v1/team/agent-templates'),
			),
		).toBe(false)
	})

	it('filters running agents and shows the empty state for errors', async () => {
		mockApi(LIST)
		const { unmount } = await renderAtPath(
			withQueryClient(<AgentTeamPage filter="actifs" />),
			'/agents',
			EXTRA,
		)
		expect(await screen.findAllByText('Au travail')).toHaveLength(1)
		expect(screen.queryByText('Disponible')).toBeNull()
		unmount()
		await renderAtPath(
			withQueryClient(<AgentTeamPage filter="erreur" />),
			'/agents',
			EXTRA,
		)
		expect(await screen.findByText('Aucun agent en erreur')).toBeTruthy()
	})

	it('filters paused agents from the API pause flag', async () => {
		mockApi({
			'GET /api/v1/team/agents': {
				items: TEAM.map((a) => (a.id === DEV.id ? { ...a, paused: true } : a)),
			},
		})
		await renderAtPath(
			withQueryClient(<AgentTeamPage filter="pause" />),
			'/agents',
			EXTRA,
		)
		const dev = await screen.findByRole('article', {
			name: 'Dev (cycle autonome)',
		})
		expect(within(dev).getByText('En pause')).toBeTruthy()
		expect(screen.getAllByRole('article')).toHaveLength(1)
	})

	it('asks the API for archived agents on the archives filter', async () => {
		const fetchMock = mockApi({ 'GET /api/v1/team/agents': { items: [] } })
		await renderAtPath(
			withQueryClient(<AgentTeamPage filter="archives" />),
			'/agents',
			EXTRA,
		)
		expect(await screen.findByText('Aucun agent archivé')).toBeTruthy()
		expect(
			fetchMock.mock.calls.some(([url]) =>
				String(url).includes('archived=true'),
			),
		).toBe(true)
	})

	it('draws the org chart from reports_to', async () => {
		mockApi(LIST)
		await renderAtPath(
			withQueryClient(<OrgChartPage />),
			'/agents/organigramme',
			EXTRA,
		)
		expect(await screen.findByRole('heading', { name: 'Agents' })).toBeTruthy()
		expect(
			screen
				.getByRole('link', { name: 'Organigramme' })
				.getAttribute('aria-current'),
		).toBe('page')
		expect(await screen.findByText('2 sous-agents')).toBeTruthy()
		expect(screen.getByText('1 sous-agent')).toBeTruthy()
		const registre = screen.getByRole('link', { name: /Registre/ })
		expect(registre.getAttribute('href')).toBe('/agents/a-registre')
		await userEvent.click(registre)
	})

	it('shows an empty org chart and its error state', async () => {
		mockApi({ 'GET /api/v1/team/agents': { items: [] } })
		const { unmount } = await renderAtPath(
			withQueryClient(<OrgChartPage />),
			'/agents/organigramme',
			EXTRA,
		)
		expect(await screen.findByText('Aucun agent')).toBeTruthy()
		unmount()
		mockApi({
			'GET /api/v1/team/agents': {
				status: 500,
				body: { code: 'internal', message: 'boom', status: 500 },
			},
		})
		await renderAtPath(
			withQueryClient(<OrgChartPage />),
			'/agents/organigramme',
			EXTRA,
		)
		expect(
			await screen.findByText("Impossible de charger l'organigramme."),
		).toBeTruthy()
	})
})
