import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { renderAtPath } from '#/components/layout/test-router'
import { SourcesPage } from '#/domain/sources/feature/sources-page'
import { source, sourceEvent } from '#/domain/sources/test-fixtures'
import { clearAuth } from '#/store/auth.store'
import { mockApi, withQueryClient } from '#/test-utils/api-mock'
import { DEV } from '#/test-utils/team-agents'

const EXTRA = [
	'/sources/nouvelle',
	'/sources/$sourceId/{-$tab}',
	'/tasks/$taskId',
]

const CHATWOOT = source('s-chatwoot', {
	name: 'Pièces Chatwoot',
	slug: 'pieces-chatwoot',
	default_agent_id: DEV.id,
	project_id: 'p-atelier',
	events_last_24h: 41,
	last_event_at: new Date(Date.now() - 5 * 60_000).toISOString(),
})
const GITLAB = source('s-gitlab', {
	name: 'GitLab',
	description: 'merge requests',
	enabled: false,
})

const ATELIER = {
	id: 'p-atelier',
	name: 'Atelier',
	aliases: [],
	archived: false,
	description: '',
	created_by: 'u',
	created_at: '2026-11-01T00:00:00Z',
	updated_at: '2026-11-01T00:00:00Z',
}

type Routes = Parameters<typeof mockApi>[0]

async function open(routes: Routes = {}) {
	const fetchMock = mockApi({
		'GET /api/v1/sources': { items: [CHATWOOT, GITLAB] },
		'GET /api/v1/team/agents': { items: [DEV] },
		'GET /api/v1/projects': { items: [{ project: ATELIER }] },
		'GET /api/v1/sources/s-chatwoot/events': { items: [], total: 0 },
		...routes,
	})
	await renderAtPath(withQueryClient(<SourcesPage />), '/sources', EXTRA)
	await screen.findByRole('link', { name: 'Pièces Chatwoot' })
	return fetchMock
}

afterEach(() => {
	vi.unstubAllGlobals()
	clearAuth()
})

describe('SourcesPage', () => {
	it('lists the real sources as cards without demo banner', async () => {
		await open()
		expect(
			screen.getByRole('heading', { name: 'Sources', level: 1 }),
		).toBeTruthy()
		expect(screen.getByText(/2 sources · 1 active/)).toBeTruthy()
		expect(
			screen
				.getByRole('link', { name: 'Pièces Chatwoot' })
				.getAttribute('href'),
		).toBe('/sources/s-chatwoot')
		const card = screen
			.getByRole('link', { name: 'Pièces Chatwoot' })
			.closest('article') as HTMLElement
		expect(within(card).getByText('Active')).toBeTruthy()
		expect(within(card).getByText('pieces-chatwoot')).toBeTruthy()
		expect(within(card).getByText(DEV.name)).toBeTruthy()
		expect(await within(card).findByText('· Atelier')).toBeTruthy()
		expect(within(card).getByText('41 évén. · 24 h')).toBeTruthy()
		const other = screen
			.getByRole('link', { name: 'GitLab' })
			.closest('article') as HTMLElement
		expect(within(other).getByText('En pause')).toBeTruthy()
		expect(
			within(other).getByText('Webhook entrant · merge requests'),
		).toBeTruthy()
		expect(within(other).getByText('Aucun agent')).toBeTruthy()
		expect(screen.queryByText(/démonstration/i)).toBeNull()
	})

	it('lists the latest events of all sources with their outcome', async () => {
		await open({
			'GET /api/v1/sources/s-chatwoot/events': {
				items: [
					sourceEvent('e1', {
						source_id: 's-chatwoot',
						received_at: '2026-11-18T10:00:00Z',
						status: 'card_created',
						summary: 'Pièce reçue',
						card_id: '7f3a2b10-0000-4000-8000-000000000001',
					}),
					sourceEvent('e2', {
						source_id: 's-chatwoot',
						received_at: '2026-11-18T09:00:00Z',
						status: 'ignored',
						summary: 'Hors filtre',
					}),
					sourceEvent('e3', {
						source_id: 's-chatwoot',
						received_at: '2026-11-18T11:00:00Z',
						status: 'failed',
						summary: 'Signature invalide',
						error: 'HMAC refusé',
					}),
				],
				total: 3,
			},
		})
		const section = screen
			.getByRole('heading', { name: 'Derniers événements' })
			.closest('section') as HTMLElement
		const items = await within(section).findAllByRole('listitem')
		expect(items.map((item) => item.textContent)).toEqual([
			expect.stringContaining('Signature invalide'),
			expect.stringContaining('Pièce reçue'),
			expect.stringContaining('Hors filtre'),
		])
		const [failed, done, skipped] = items as HTMLElement[]
		expect(within(failed as HTMLElement).getByText('En échec')).toBeTruthy()
		expect(within(failed as HTMLElement).getByText('HMAC refusé')).toBeTruthy()
		expect(
			within(failed as HTMLElement)
				.getByRole('link', { name: 'Détails' })
				.getAttribute('href'),
		).toBe('/sources/s-chatwoot/evenements')
		expect(within(done as HTMLElement).getByText('Traité')).toBeTruthy()
		expect(
			within(done as HTMLElement).getByText('Pièces Chatwoot'),
		).toBeTruthy()
		expect(
			within(done as HTMLElement).getByRole('link', { name: 'Voir la tâche' }),
		).toBeTruthy()
		expect(within(skipped as HTMLElement).getByText('Ignoré')).toBeTruthy()
		expect(within(skipped as HTMLElement).queryByRole('link')).toBeNull()
	})

	it('says when no event arrived yet', async () => {
		await open()
		expect(
			await screen.findByText("Aucun événement reçu pour l'instant."),
		).toBeTruthy()
	})

	it('shows a load error for the latest events', async () => {
		await open({
			'GET /api/v1/sources/s-chatwoot/events': {
				status: 500,
				body: { code: 'boom', message: 'boom', status: 500 },
			},
		})
		expect(
			await screen.findByText('Impossible de charger les derniers événements.'),
		).toBeTruthy()
	})

	it('filters by search', async () => {
		const user = userEvent.setup()
		await open()
		await user.type(screen.getByLabelText('Rechercher une source'), 'merge')
		expect(screen.queryByRole('link', { name: 'Pièces Chatwoot' })).toBeNull()
		expect(screen.getByRole('link', { name: 'GitLab' })).toBeTruthy()
		await user.type(screen.getByLabelText('Rechercher une source'), 'zzz')
		expect(screen.getByText('Aucune source ne correspond')).toBeTruthy()
	})

	it('asks for the archived sources', async () => {
		const user = userEvent.setup()
		const fetchMock = await open()
		await user.click(screen.getByRole('button', { name: 'Voir les archivées' }))
		await waitFor(() =>
			expect(
				fetchMock.mock.calls.some(
					([url]) =>
						new URL(String(url)).searchParams.get('archived') === 'true',
				),
			).toBe(true),
		)
	})

	it('pauses a source through the API', async () => {
		const user = userEvent.setup()
		const fetchMock = await open({
			'PATCH /api/v1/sources/s-chatwoot': { ...CHATWOOT, enabled: false },
		})
		await user.click(
			screen.getByRole('switch', { name: 'Activer Pièces Chatwoot' }),
		)
		expect(
			await screen.findByText('Source en pause : Pièces Chatwoot'),
		).toBeTruthy()
		const patch = fetchMock.mock.calls.find(
			([, init]) => init?.method === 'PATCH',
		)
		expect(JSON.parse(String(patch?.[1]?.body))).toEqual({ enabled: false })
	})

	it('shows an empty state', async () => {
		mockApi({
			'GET /api/v1/sources': { items: [] },
			'GET /api/v1/team/agents': { items: [] },
		})
		await renderAtPath(withQueryClient(<SourcesPage />), '/sources', EXTRA)
		expect(await screen.findByText('Aucune source')).toBeTruthy()
		expect(
			screen
				.getByRole('link', { name: 'Créer une source' })
				.getAttribute('href'),
		).toBe('/sources/nouvelle')
		expect(screen.queryByLabelText('Rechercher une source')).toBeNull()
		expect(screen.queryByText('Derniers événements')).toBeNull()
	})

	it('shows a load error', async () => {
		mockApi({
			'GET /api/v1/sources': {
				status: 500,
				body: { code: 'boom', message: 'boom', status: 500 },
			},
		})
		await renderAtPath(withQueryClient(<SourcesPage />), '/sources', EXTRA)
		expect(
			await screen.findByText('Impossible de charger les sources.'),
		).toBeTruthy()
	})
})
