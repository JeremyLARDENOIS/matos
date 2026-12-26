import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { renderAtPath } from '#/components/layout/test-router'
import { bundleText } from '#/domain/agent-team/agent-bundle'
import { ImportAgent } from '#/domain/agent-team/feature/import-agent'
import { clearAuth } from '#/store/auth.store'
import { agentBundle } from '#/test-utils/agent-bundle'
import { mockApi, withQueryClient } from '#/test-utils/api-mock'
import { TEAM, teamAgent } from '#/test-utils/team-agents'

const IMPORT = 'POST /api/v1/team/agents/import'

async function open(routes: Parameters<typeof mockApi>[0] = {}) {
	const fetchMock = mockApi({
		'GET /api/v1/team/agents': { items: TEAM },
		...routes,
	})
	const { router } = await renderAtPath(
		withQueryClient(<ImportAgent />),
		'/agents',
		['/agents', '/agents/$agentId/{-$tab}'],
	)
	await screen.findByRole('button', { name: 'Importer' })
	return { fetchMock, router }
}

const choose = (text: string) =>
	userEvent
		.setup({ pointerEventsCheck: 0 })
		.upload(
			screen.getByLabelText("Fichier d'agent"),
			new File([text], 'agent.json', { type: 'application/json' }),
		)

const posts = (fetchMock: ReturnType<typeof mockApi>) =>
	fetchMock.mock.calls.filter(([, init]) => init?.method === 'POST')

describe('importing an agent', () => {
	afterEach(() => {
		vi.unstubAllGlobals()
		clearAuth()
	})

	it('shows what the file holds, then adds the agent and opens its runtime', async () => {
		const { fetchMock, router } = await open({
			[IMPORT]: {
				status: 201,
				body: teamAgent('a-new', 'Qualification de leads', { paused: true }),
			},
		})
		await choose(bundleText(agentBundle()))

		const dialog = await screen.findByRole('dialog', {
			name: 'Importer « Qualification de leads »',
		})
		for (const text of [
			'Trie les domaines.',
			'Claude Haiku 5.5',
			'Tu tries.',
			'Cherche le SSO.',
			"L'agent arrive en pause.",
			'Chaque écriture attend ton approbation.',
			'Connecteurs à lui donner : odoo.',
			'Dépôts à lui donner : acme/web.',
		])
			expect(within(dialog).getByText(text)).toBeTruthy()
		expect(within(dialog).queryByText(/Ce nom est déjà pris/)).toBeNull()
		expect(posts(fetchMock)).toHaveLength(0)

		await userEvent.click(
			within(dialog).getByRole('button', { name: "Importer l'agent" }),
		)
		await waitFor(() =>
			expect(router.state.location.pathname).toBe('/agents/a-new/runtime'),
		)
		expect(screen.queryByRole('dialog')).toBeNull()
		expect(posts(fetchMock)).toHaveLength(1)
		expect(JSON.parse(String(posts(fetchMock)[0]?.[1]?.body))).toEqual(
			agentBundle(),
		)
	})

	it('says that a copy is added when the name is taken', async () => {
		await open()
		const bundle = agentBundle()
		await choose(
			bundleText({
				...bundle,
				agent: { ...bundle.agent, name: 'CHIEF OF STAFF' },
			}),
		)
		expect(await screen.findByText(/Ce nom est déjà pris/)).toBeTruthy()
	})

	it('does not promise writes to a read-only agent', async () => {
		await open()
		const bundle = agentBundle()
		await choose(
			bundleText({
				...bundle,
				agent: { ...bundle.agent, settings: { autonomy: 'read_only' } },
			}),
		)
		expect(
			await screen.findByText("Il lit et rapporte : il n'écrit rien."),
		).toBeTruthy()
	})

	it('refuses another file and lets the user choose again', async () => {
		const { fetchMock } = await open()
		await choose('{"nodes": []}')
		const alert = await screen.findByRole('alert')
		expect(alert.textContent).toBe(
			"Ce fichier n'est pas un agent exporté depuis Matos.",
		)
		expect(
			screen.queryByRole('button', { name: "Importer l'agent" }),
		).toBeNull()

		await choose(bundleText(agentBundle()))
		expect(
			await screen.findByRole('button', { name: "Importer l'agent" }),
		).toBeTruthy()
		expect(screen.queryByRole('alert')).toBeNull()
		expect(posts(fetchMock)).toHaveLength(0)
	})

	it('keeps the preview open when the server refuses', async () => {
		await open({
			[IMPORT]: {
				status: 403,
				body: { code: 'forbidden', message: 'no', status: 403 },
			},
		})
		await choose(bundleText(agentBundle()))
		await userEvent.click(
			await screen.findByRole('button', { name: "Importer l'agent" }),
		)
		expect((await screen.findByRole('alert')).textContent).toBe(
			'Seuls les administrateurs peuvent importer un agent.',
		)
		expect(screen.getByText('Tu tries.')).toBeTruthy()
	})
})
