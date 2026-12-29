import { cleanup, render, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { RunCheckpoints } from '#/domain/tasks/ui/run-checkpoints'
import { mockApi, withQueryClient } from '#/test-utils/api-mock'

afterEach(() => {
	cleanup()
	vi.unstubAllGlobals()
})

const step = (seq: number, extra = {}) => ({
	seq,
	tool: 'Edit',
	files: ['src/a.ts', 'src/b.ts'],
	insertions: 3,
	deletions: 1,
	truncated: false,
	patch_bytes: 40,
	created_at: '2026-12-19T10:00:00Z',
	...extra,
})

describe('RunCheckpoints', () => {
	it('lists the steps of a run', async () => {
		mockApi({
			'GET /api/v1/runs/r1/checkpoints': { checkpoints: [step(1), step(2)] },
		})
		render(withQueryClient(<RunCheckpoints runId="r1" enabled />))
		expect(
			await screen.findByText('Étape 1 · Edit · +3 −1 · 2 fichiers'),
		).toBeTruthy()
		expect(screen.getByText('Étape 2 · Edit · +3 −1 · 2 fichiers')).toBeTruthy()
	})

	it('shows the diff of the chosen step', async () => {
		mockApi({
			'GET /api/v1/runs/r1/checkpoints': { checkpoints: [step(1), step(2)] },
			'GET /api/v1/runs/r1/checkpoints/2': {
				...step(2),
				sha256: 'x',
				patch: '@@ -1 +1 @@\n-old\n+new\n',
			},
		})
		render(withQueryClient(<RunCheckpoints runId="r1" enabled />))
		await userEvent.click(await screen.findByText(/Étape 2/))
		const added = await screen.findByText('+new')
		expect(added.getAttribute('data-kind')).toBe('add')
		expect(screen.getByText('-old').getAttribute('data-kind')).toBe('remove')
	})

	it('explains a truncated step and lists its files', async () => {
		const fetchMock = mockApi({
			'GET /api/v1/runs/r1/checkpoints': {
				checkpoints: [step(1, { truncated: true })],
			},
		})
		render(withQueryClient(<RunCheckpoints runId="r1" enabled />))
		await userEvent.click(await screen.findByText(/Étape 1/))
		expect(
			await screen.findByText(
				'Diff trop volumineux, seules les statistiques sont gardées',
			),
		).toBeTruthy()
		expect(screen.getByText('src/a.ts')).toBeTruthy()
		expect(
			fetchMock.mock.calls.some(([url]) =>
				String(url).endsWith('/checkpoints/1'),
			),
		).toBe(false)
	})

	it('renders nothing for a run without checkpoints', async () => {
		const fetchMock = mockApi({
			'GET /api/v1/runs/r1/checkpoints': { checkpoints: [] },
		})
		const { container } = render(
			withQueryClient(<RunCheckpoints runId="r1" enabled />),
		)
		await waitFor(() => expect(fetchMock).toHaveBeenCalled())
		expect(container.innerHTML).toBe('')
	})

	it('does not fetch when disabled', () => {
		const fetchMock = mockApi({})
		render(withQueryClient(<RunCheckpoints runId="r1" enabled={false} />))
		expect(fetchMock).not.toHaveBeenCalled()
	})
})
