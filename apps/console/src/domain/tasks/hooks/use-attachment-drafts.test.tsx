import { act, renderHook, waitFor } from '@testing-library/react'
import type { ReactNode } from 'react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { useAttachmentDrafts } from '#/domain/tasks/hooks/use-attachment-drafts'
import { clearAuth } from '#/store/auth.store'
import { mockApi, withQueryClient } from '#/test-utils/api-mock'

const file = (name: string, type = 'image/png') =>
	new File(['x'], name, { type })

const wrapper = ({ children }: { children: ReactNode }) =>
	withQueryClient(children)

const stored = (id: string, name: string) => ({
	status: 201,
	body: {
		id,
		name,
		media_type: 'image/png',
		size_bytes: 1,
		created_at: '2026-11-01T00:00:00Z',
	},
})

beforeEach(() => {
	let n = 0
	URL.createObjectURL = vi.fn(() => `blob:preview-${++n}`)
	URL.revokeObjectURL = vi.fn()
})

afterEach(() => {
	vi.unstubAllGlobals()
	clearAuth()
})

describe('useAttachmentDrafts', () => {
	it('uploads on selection and exposes the ids once stored', async () => {
		mockApi({ 'POST /api/v1/attachments': stored('att-1', 'a.png') })
		const { result } = renderHook(() => useAttachmentDrafts(), { wrapper })
		act(() => result.current.add([file('a.png')]))
		expect(result.current.drafts[0]?.status).toBe('uploading')
		expect(result.current.pending).toBe(true)
		await waitFor(() => expect(result.current.pending).toBe(false))
		expect(result.current.ids).toEqual(['att-1'])
		expect(result.current.drafts[0]?.preview).toBe('blob:preview-1')
	})

	it('keeps the files that hold a text when it is asked to, and says so', async () => {
		mockApi({ 'POST /api/v1/attachments': stored('att-1', 'devis.pdf') })
		const { result } = renderHook(() => useAttachmentDrafts('readable'), {
			wrapper,
		})
		act(() =>
			result.current.add([
				file('a.png'),
				file('devis.pdf', 'application/pdf'),
				file('point.m4a', ''),
			]),
		)
		expect(result.current.drafts.map((draft) => draft.name)).toEqual([
			'devis.pdf',
			'point.m4a',
		])
		expect(result.current.notice).toBe(
			'Une conversation accepte les PDF, les fichiers audio et les vidéos MP4 ou WebM.',
		)
		await waitFor(() => expect(result.current.ids).toHaveLength(2))
	})

	it('deletes a stored file when it is removed', async () => {
		const fetchMock = mockApi({
			'POST /api/v1/attachments': stored('att-1', 'a.png'),
			'DELETE /api/v1/attachments/att-1': { status: 204, body: undefined },
		})
		const { result } = renderHook(() => useAttachmentDrafts(), { wrapper })
		act(() => result.current.add([file('a.png')]))
		await waitFor(() => expect(result.current.ids).toEqual(['att-1']))
		act(() => result.current.remove(result.current.drafts[0]?.key ?? ''))
		expect(result.current.drafts).toEqual([])
		expect(URL.revokeObjectURL).toHaveBeenCalledWith('blob:preview-1')
		await waitFor(() =>
			expect(
				fetchMock.mock.calls.some(
					([url, init]) =>
						String(url).endsWith('/api/v1/attachments/att-1') &&
						init?.method === 'DELETE',
				),
			).toBe(true),
		)
	})

	it('keeps at most five files per message', async () => {
		mockApi({ 'POST /api/v1/attachments': stored('att-1', 'a.png') })
		const { result } = renderHook(() => useAttachmentDrafts(), { wrapper })
		act(() =>
			result.current.add(
				['1', '2', '3', '4', '5', '6'].map((n) => file(`${n}.png`)),
			),
		)
		expect(result.current.drafts).toHaveLength(5)
		expect(result.current.notice).toBe('5 pièces jointes au plus par message.')
		await waitFor(() => expect(result.current.pending).toBe(false))
	})

	it('reports the status of a refused file in French', async () => {
		mockApi({
			'POST /api/v1/attachments': {
				status: 415,
				body: {
					code: 'attachment_type_unsupported',
					message: 'x',
					status: 415,
				},
			},
		})
		const { result } = renderHook(() => useAttachmentDrafts(), { wrapper })
		act(() => result.current.add([file('a.gif', 'image/gif')]))
		await waitFor(() =>
			expect(result.current.drafts[0]?.message).toBe(
				'Format non pris en charge : PDF, PNG, JPEG, WebP, MP3, M4A, WAV, OGG, AAC, MP4 ou WebM.',
			),
		)
		expect(result.current.ids).toEqual([])
	})

	it('clears everything after a send without deleting the files', async () => {
		const fetchMock = mockApi({
			'POST /api/v1/attachments': stored('att-1', 'a.png'),
		})
		const { result } = renderHook(() => useAttachmentDrafts(), { wrapper })
		act(() => result.current.add([file('a.png')]))
		await waitFor(() => expect(result.current.ids).toEqual(['att-1']))
		act(() => result.current.reset())
		expect(result.current.drafts).toEqual([])
		expect(
			fetchMock.mock.calls.some(([, init]) => init?.method === 'DELETE'),
		).toBe(false)
	})
})
