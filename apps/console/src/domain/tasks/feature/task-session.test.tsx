import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, describe, expect, it, vi } from 'vitest'
import type { Schemas } from '#/api/api.client'
import { renderAtPath } from '#/components/layout/test-router'
import { TaskSession } from '#/domain/tasks/feature/task-session'
import { clearAuth } from '#/store/auth.store'
import { mockApi, withQueryClient } from '#/test-utils/api-mock'

const CARD = 'c0000000-0000-4000-8000-000000000001'
const SESSIONS = `GET /api/v1/cards/${CARD}/sessions`

function session(
	id: string,
	agentId: string,
	status: string,
	extra: Partial<Schemas.SessionResponse> = {},
): Schemas.SessionResponse {
	return {
		id,
		card_id: CARD,
		agent_id: agentId,
		runner_id: 'poste',
		harness: 'codex',
		branch: `matos/${id}`,
		status,
		cli_session_id: 'thread-1',
		created_at: '2026-12-05T10:00:00Z',
		last_turn_at: null,
		integration: { pending: false },
		review: { rounds: 0 },
		...extra,
	}
}

const NAMES: Record<string, string> = { dev: 'Dev', review: 'Relecteur' }

async function open(
	routes: Parameters<typeof mockApi>[0],
	props: { running?: boolean; agentId?: string | null } = {},
) {
	const fetchMock = mockApi(routes)
	const notify = vi.fn()
	await renderAtPath(
		withQueryClient(
			<TaskSession
				cardId={CARD}
				agentId={props.agentId === undefined ? 'dev' : props.agentId}
				agentName={(id) => NAMES[id] ?? id}
				running={props.running ?? false}
				notify={notify}
			/>,
		),
		'/',
	)
	return { fetchMock, notify }
}

function bodies(fetchMock: ReturnType<typeof mockApi>) {
	return fetchMock.mock.calls
		.filter(([, init]) => init?.method === 'POST')
		.map(([, init]) => JSON.parse(String(init?.body ?? 'null')))
}

function posts(fetchMock: ReturnType<typeof mockApi>) {
	return fetchMock.mock.calls
		.filter(([, init]) => init?.method === 'POST')
		.map(([url]) => new URL(String(url)).pathname)
}

afterEach(() => {
	vi.unstubAllGlobals()
	clearAuth()
})

describe('TaskSession', () => {
	it("shows the assignee's active session: runner, CLI and branch", async () => {
		await open({
			[SESSIONS]: {
				items: [
					session('s3', 'review', 'active'),
					session('s2', 'dev', 'active', { runner_id: 'vm2' }),
					session('s1', 'dev', 'closed'),
				],
			},
		})
		const block = await screen.findByRole('region', { name: 'Session' })
		expect(within(block).getByText('Active')).toBeTruthy()
		expect(within(block).getByText('Dev')).toBeTruthy()
		expect(within(block).getByText('vm2')).toBeTruthy()
		expect(within(block).getByText('Codex')).toBeTruthy()
		expect(within(block).getByText('matos/s2')).toBeTruthy()
	})

	it('shows nothing without an active session', async () => {
		const { fetchMock } = await open({
			[SESSIONS]: { items: [session('s1', 'dev', 'closed')] },
		})
		await waitFor(() => expect(fetchMock).toHaveBeenCalled())
		expect(screen.queryByRole('region', { name: 'Session' })).toBeNull()
	})

	it('starts over after a confirmation and says so', async () => {
		const user = userEvent.setup()
		const { fetchMock, notify } = await open({
			[SESSIONS]: { items: [session('s2', 'dev', 'active')] },
			[`POST /api/v1/cards/${CARD}/sessions/s2/close`]: session(
				's2',
				'dev',
				'closed',
			),
		})
		await user.click(
			await screen.findByRole('button', { name: 'Repartir de zéro' }),
		)
		const dialog = await screen.findByRole('alertdialog')
		expect(within(dialog).getByText(/nouvelle branche/)).toBeTruthy()
		expect(posts(fetchMock)).toEqual([])
		await user.click(
			within(dialog).getByRole('button', { name: 'Repartir de zéro' }),
		)
		await waitFor(() =>
			expect(posts(fetchMock)).toEqual([
				`/api/v1/cards/${CARD}/sessions/s2/close`,
			]),
		)
		await waitFor(() =>
			expect(notify).toHaveBeenCalledWith(
				expect.stringMatching(/^Session close/),
			),
		)
	})

	it('explains a refused close', async () => {
		const user = userEvent.setup()
		const { notify } = await open({
			[SESSIONS]: { items: [session('s2', 'dev', 'active')] },
			[`POST /api/v1/cards/${CARD}/sessions/s2/close`]: {
				status: 409,
				body: { code: 'conflict', message: 'x', status: 409 },
			},
		})
		await user.click(
			await screen.findByRole('button', { name: 'Repartir de zéro' }),
		)
		const dialog = await screen.findByRole('alertdialog')
		await user.click(
			within(dialog).getByRole('button', { name: 'Repartir de zéro' }),
		)
		await waitFor(() =>
			expect(notify).toHaveBeenCalledWith(
				expect.stringMatching(/un tour est en cours/),
			),
		)
	})

	it('cannot start over while a turn is going', async () => {
		await open(
			{ [SESSIONS]: { items: [session('s2', 'dev', 'active')] } },
			{ running: true },
		)
		const button = await screen.findByRole('button', {
			name: 'Repartir de zéro',
		})
		expect((button as HTMLButtonElement).disabled).toBe(true)
	})

	it('integrates by the chosen mode into the chosen branch and says so', async () => {
		const user = userEvent.setup()
		const { fetchMock, notify } = await open({
			[SESSIONS]: { items: [session('s2', 'dev', 'active')] },
			[`POST /api/v1/cards/${CARD}/sessions/s2/integrate`]: {
				status: 202,
				body: session('s2', 'dev', 'active', {
					integration: {
						pending: true,
						mode: 'direct',
						target_branch: 'release',
					},
				}),
			},
		})
		await user.click(await screen.findByRole('button', { name: 'Intégrer' }))
		const dialog = await screen.findByRole('dialog')
		await user.click(within(dialog).getByRole('radio', { name: /Push direct/ }))
		await user.type(within(dialog).getByRole('textbox'), 'release')
		expect(posts(fetchMock)).toEqual([])
		await user.click(within(dialog).getByRole('button', { name: 'Intégrer' }))
		await waitFor(() =>
			expect(posts(fetchMock)).toEqual([
				`/api/v1/cards/${CARD}/sessions/s2/integrate`,
			]),
		)
		expect(bodies(fetchMock)).toEqual([
			{ mode: 'direct', target_branch: 'release' },
		])
		await waitFor(() =>
			expect(notify).toHaveBeenCalledWith(
				expect.stringMatching(/^Intégration demandée/),
			),
		)
	})

	it('sends no target branch when left empty, for the default one', async () => {
		const user = userEvent.setup()
		const { fetchMock } = await open({
			[SESSIONS]: { items: [session('s2', 'dev', 'active')] },
			[`POST /api/v1/cards/${CARD}/sessions/s2/integrate`]: {
				status: 202,
				body: session('s2', 'dev', 'active'),
			},
		})
		await user.click(await screen.findByRole('button', { name: 'Intégrer' }))
		const dialog = await screen.findByRole('dialog')
		await user.click(within(dialog).getByRole('button', { name: 'Intégrer' }))
		await waitFor(() =>
			expect(bodies(fetchMock)).toEqual([
				{ mode: 'pull_request', target_branch: null },
			]),
		)
	})

	it('shows the pull request of the last integration', async () => {
		await open({
			[SESSIONS]: {
				items: [
					session('s2', 'dev', 'active', {
						integration: {
							pending: false,
							ok: true,
							mode: 'pull_request',
							target_branch: 'main',
							url: 'https://forge.example/pr/7',
						},
					}),
				],
			},
		})
		const block = await screen.findByRole('region', { name: 'Session' })
		expect(
			within(block).getByText('pull request ouverte vers main'),
		).toBeTruthy()
		const link = within(block).getByRole('link', {
			name: 'Voir la pull request',
		})
		expect(link.getAttribute('href')).toBe('https://forge.example/pr/7')
	})

	it('shows why the last integration failed', async () => {
		await open({
			[SESSIONS]: {
				items: [
					session('s2', 'dev', 'active', {
						integration: {
							pending: false,
							ok: false,
							mode: 'direct',
							target_branch: 'main',
							reason: 'conflit avec main sur : README.md',
						},
					}),
				],
			},
		})
		const block = await screen.findByRole('region', { name: 'Session' })
		expect(
			within(block).getByText(
				'échec dans main : conflit avec main sur : README.md',
			),
		).toBeTruthy()
	})

	it('cannot integrate while a turn is going or an integration waits', async () => {
		await open(
			{ [SESSIONS]: { items: [session('s2', 'dev', 'active')] } },
			{ running: true },
		)
		const button = await screen.findByRole('button', { name: 'Intégrer' })
		expect((button as HTMLButtonElement).disabled).toBe(true)
	})

	it('waits for the runner once an integration is asked', async () => {
		await open({
			[SESSIONS]: {
				items: [
					session('s2', 'dev', 'active', {
						integration: { pending: true, target_branch: 'main' },
					}),
				],
			},
		})
		const button = await screen.findByRole('button', { name: 'Intégrer' })
		expect((button as HTMLButtonElement).disabled).toBe(true)
		expect(screen.getByText('en cours dans main…')).toBeTruthy()
	})

	it('explains a refused integration', async () => {
		const user = userEvent.setup()
		const { notify } = await open({
			[SESSIONS]: { items: [session('s2', 'dev', 'active')] },
			[`POST /api/v1/cards/${CARD}/sessions/s2/integrate`]: {
				status: 409,
				body: {
					code: 'conflict',
					message: "la session n'a pas encore travaillé : rien à intégrer",
					status: 409,
				},
			},
		})
		await user.click(await screen.findByRole('button', { name: 'Intégrer' }))
		const dialog = await screen.findByRole('dialog')
		await user.click(within(dialog).getByRole('button', { name: 'Intégrer' }))
		await waitFor(() =>
			expect(notify).toHaveBeenCalledWith(
				"Intégration impossible : la session n'a pas encore travaillé : rien à intégrer.",
			),
		)
	})

	const reviewed = (
		state: string,
		extra: Partial<Schemas.SessionReviewResponse> = {},
	): Partial<Schemas.SessionResponse> => ({
		review: {
			state,
			rounds: 1,
			last: {
				run_id: 'r1',
				harness: 'claude',
				reduced_independence: false,
				automatic: true,
				created_at: '2026-12-05T10:00:00Z',
				verdict: 'changes_requested',
				objections: [
					{ file: 'src/parser.rs', line: 12, text: "l'en-tête vide" },
					{ text: 'la doc manque' },
				],
				criteria: [],
			},
			...extra,
		},
	})

	it('shows a review going and who reviews, and cannot ask another', async () => {
		await open({
			[SESSIONS]: {
				items: [
					session('s2', 'dev', 'active', {
						review: {
							state: 'reviewing',
							rounds: 0,
							last: {
								run_id: 'r1',
								harness: 'claude',
								reduced_independence: true,
								automatic: true,
								created_at: '2026-12-05T10:00:00Z',
								objections: [],
								criteria: [],
							},
						},
					}),
				],
			},
		})
		const block = await screen.findByRole('region', { name: 'Session' })
		expect(within(block).getByText('en relecture…')).toBeTruthy()
		expect(
			within(block).getByText(/par Claude Code \(indépendance réduite\)/),
		).toBeTruthy()
		const button = within(block).getByRole('button', { name: 'Relire' })
		expect((button as HTMLButtonElement).disabled).toBe(true)
	})

	it("lists the last verdict's objections", async () => {
		await open({
			[SESSIONS]: {
				items: [session('s2', 'dev', 'active', reviewed('changes_requested'))],
			},
		})
		const block = await screen.findByRole('region', { name: 'Session' })
		expect(within(block).getByText('objections (2)')).toBeTruthy()
		const list = within(block).getByRole('list', {
			name: 'Objections du relecteur',
		})
		expect(
			within(list).getByText("src/parser.rs:12 : l'en-tête vide"),
		).toBeTruthy()
		expect(within(list).getByText('la doc manque')).toBeTruthy()
	})

	it('says why the loop waits for a decision, and that it was approved', async () => {
		await open({
			[SESSIONS]: {
				items: [
					session(
						's2',
						'dev',
						'active',
						reviewed('waiting_decision', {
							reason: 'objections encore présentes après 2 tour(s)',
						}),
					),
					session('s3', 'review', 'active', {
						review: { state: 'approved', rounds: 0 },
					}),
				],
			},
		})
		expect(
			await screen.findByText(
				'attend une décision : objections encore présentes après 2 tour(s)',
			),
		).toBeTruthy()
		const button = screen.getByRole('button', { name: 'Relire' })
		expect((button as HTMLButtonElement).disabled).toBe(false)
	})

	it('shows an approval', async () => {
		await open({
			[SESSIONS]: {
				items: [
					session('s2', 'dev', 'active', {
						review: { state: 'approved', rounds: 0 },
					}),
				],
			},
		})
		expect(await screen.findByText('approuvée')).toBeTruthy()
	})

	it('asks for a review and says so', async () => {
		const user = userEvent.setup()
		const { fetchMock, notify } = await open({
			[SESSIONS]: { items: [session('s2', 'dev', 'active')] },
			[`POST /api/v1/cards/${CARD}/sessions/s2/review`]: session(
				's2',
				'dev',
				'active',
				{ review: { state: 'reviewing', rounds: 0 } },
			),
		})
		await user.click(await screen.findByRole('button', { name: 'Relire' }))
		await waitFor(() =>
			expect(posts(fetchMock)).toEqual([
				`/api/v1/cards/${CARD}/sessions/s2/review`,
			]),
		)
		await waitFor(() =>
			expect(notify).toHaveBeenCalledWith(
				'Relecture demandée : le verdict arrive dans la tâche, par un commentaire',
			),
		)
	})

	it('explains a refused review, and cannot ask one while a turn is going', async () => {
		const user = userEvent.setup()
		const { notify } = await open({
			[SESSIONS]: { items: [session('s2', 'dev', 'active')] },
			[`POST /api/v1/cards/${CARD}/sessions/s2/review`]: {
				status: 409,
				body: {
					code: 'conflict',
					message: "aucun relecteur indépendant n'est disponible",
					status: 409,
				},
			},
		})
		await user.click(await screen.findByRole('button', { name: 'Relire' }))
		await waitFor(() =>
			expect(notify).toHaveBeenCalledWith(
				"Relecture impossible : aucun relecteur indépendant n'est disponible.",
			),
		)
	})

	it('cannot ask for a review while a turn is going', async () => {
		await open(
			{ [SESSIONS]: { items: [session('s2', 'dev', 'active')] } },
			{ running: true },
		)
		const button = await screen.findByRole('button', { name: 'Relire' })
		expect((button as HTMLButtonElement).disabled).toBe(true)
	})
})
