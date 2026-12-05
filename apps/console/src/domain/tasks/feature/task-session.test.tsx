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
})
