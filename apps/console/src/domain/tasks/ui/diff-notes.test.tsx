import { cleanup, render, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { DiffNoteDrafts } from '#/domain/tasks/ui/diff-notes'
import { RunCheckpoints } from '#/domain/tasks/ui/run-checkpoints'
import { mockApi, withQueryClient } from '#/test-utils/api-mock'

afterEach(() => {
	cleanup()
	vi.unstubAllGlobals()
})

const step = {
	seq: 2,
	tool: 'Edit',
	files: ['src/a.ts'],
	insertions: 2,
	deletions: 1,
	truncated: false,
	patch_bytes: 40,
	created_at: '2026-12-19T10:00:00Z',
}

const PATCH =
	'--- a/src/a.ts\n+++ b/src/a.ts\n@@ -1,2 +1,3 @@\n keep\n-old\n+new\n+more\n'

const note = (id: string, extra = {}) => ({
	id,
	card_id: 'c1',
	run_id: 'r1',
	step_id: 2,
	path: 'src/a.ts',
	start_line: 2,
	end_line: 3,
	side: 'new',
	body: `Note ${id}`,
	status: 'draft',
	author_subject: 'user-1',
	created_at: '2026-12-19T10:00:00Z',
	updated_at: '2026-12-19T10:00:00Z',
	...extra,
})

function bodyOf(
	fetchMock: ReturnType<typeof mockApi>,
	method: string,
	path: string,
): unknown {
	const call = fetchMock.mock.calls.find(
		([url, init]) =>
			new URL(String(url)).pathname === path && init?.method === method,
	)
	return call ? JSON.parse(String(call[1]?.body)) : undefined
}

describe('annotating a step diff', () => {
	it('drafts a note on a range picked with a click then a shift-click', async () => {
		const fetchMock = mockApi({
			'GET /api/v1/runs/r1/checkpoints': { checkpoints: [step] },
			'GET /api/v1/runs/r1/checkpoints/2': {
				...step,
				sha256: 'x',
				patch: PATCH,
			},
			'GET /api/v1/cards/c1/diff-notes': { items: [] },
			'POST /api/v1/cards/c1/diff-notes': { status: 201, body: note('n1') },
		})
		const user = userEvent.setup()
		render(withQueryClient(<RunCheckpoints runId="r1" enabled cardId="c1" />))
		await user.click(await screen.findByText(/Étape 2/))

		await user.click(
			await screen.findByRole('button', {
				name: 'Ligne 2 de src/a.ts (côté nouveau)',
			}),
		)
		await user.keyboard('{Shift>}')
		await user.click(
			screen.getByRole('button', {
				name: 'Ligne 3 de src/a.ts (côté nouveau)',
			}),
		)
		await user.keyboard('{/Shift}')
		await user.type(
			screen.getByRole('textbox', { name: 'Note sur les lignes choisies' }),
			'Renomme',
		)
		await user.click(screen.getByRole('button', { name: 'Ajouter la note' }))

		await waitFor(() =>
			expect(bodyOf(fetchMock, 'POST', '/api/v1/cards/c1/diff-notes')).toEqual({
				run_id: 'r1',
				step_id: 2,
				path: 'src/a.ts',
				start_line: 2,
				end_line: 3,
				side: 'new',
				body: 'Renomme',
			}),
		)
	})

	it('shows a sent note under its last line and resolves it', async () => {
		const fetchMock = mockApi({
			'GET /api/v1/runs/r1/checkpoints': { checkpoints: [step] },
			'GET /api/v1/runs/r1/checkpoints/2': {
				...step,
				sha256: 'x',
				patch: PATCH,
			},
			'GET /api/v1/cards/c1/diff-notes': {
				items: [note('n1', { status: 'sent', body: 'Simplifie' })],
			},
			'PATCH /api/v1/cards/c1/diff-notes/n1': note('n1', {
				status: 'resolved',
			}),
		})
		const user = userEvent.setup()
		render(withQueryClient(<RunCheckpoints runId="r1" enabled cardId="c1" />))
		await user.click(await screen.findByText(/Étape 2/))

		expect(await screen.findByText('Simplifie')).toBeTruthy()
		await user.click(screen.getByRole('button', { name: 'Résolue' }))

		await waitFor(() =>
			expect(
				bodyOf(fetchMock, 'PATCH', '/api/v1/cards/c1/diff-notes/n1'),
			).toEqual({ status: 'resolved' }),
		)
	})
})

describe('DiffNoteDrafts', () => {
	it('lists the drafts and sends them all in one message', async () => {
		const fetchMock = mockApi({
			'GET /api/v1/cards/c1/diff-notes': {
				items: [
					note('n1'),
					note('n2', { path: 'README.md', start_line: 4, end_line: 4 }),
					note('n3', { status: 'sent' }),
				],
			},
			'POST /api/v1/cards/c1/diff-notes/send': {
				comment: {
					id: 'm1',
					body: 'x',
					author_subject: 'user-1',
					created_at: '2026-12-19T10:00:00Z',
					attachments: [],
				},
				notes: [],
				agent_run: { run_id: 'r2' },
			},
		})
		const onSent = vi.fn()
		const user = userEvent.setup()
		render(withQueryClient(<DiffNoteDrafts cardId="c1" onSent={onSent} />))

		expect(
			await screen.findByText('README.md ligne 4 (côté nouveau)'),
		).toBeTruthy()
		expect(screen.queryByText('Note n3')).toBeNull()
		await user.click(
			screen.getByRole('button', { name: "Envoyer 2 notes à l'agent" }),
		)

		await waitFor(() => expect(onSent).toHaveBeenCalledWith({ run_id: 'r2' }))
		expect(
			fetchMock.mock.calls.some(
				([url, init]) =>
					String(url).endsWith('/diff-notes/send') && init?.method === 'POST',
			),
		).toBe(true)
	})

	it('deletes a draft', async () => {
		const fetchMock = mockApi({
			'GET /api/v1/cards/c1/diff-notes': { items: [note('n1')] },
			'DELETE /api/v1/cards/c1/diff-notes/n1': { status: 204, body: null },
		})
		const user = userEvent.setup()
		render(withQueryClient(<DiffNoteDrafts cardId="c1" />))

		await user.click(
			await screen.findByRole('button', {
				name: 'Supprimer la note sur src/a.ts lignes 2-3 (côté nouveau)',
			}),
		)

		await waitFor(() =>
			expect(
				fetchMock.mock.calls.some(
					([url, init]) =>
						String(url).endsWith('/diff-notes/n1') && init?.method === 'DELETE',
				),
			).toBe(true),
		)
	})
})
