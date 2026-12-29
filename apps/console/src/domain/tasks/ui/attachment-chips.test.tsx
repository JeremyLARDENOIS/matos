import {
	cleanup,
	fireEvent,
	render,
	screen,
	waitFor,
} from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { api } from '#/api'
import {
	DraftChips,
	MessageAttachments,
} from '#/domain/tasks/ui/attachment-chips'
import { clearAuth, setAuth } from '#/store/auth.store'

const pdf = vi.hoisted(() => ({
	pages: 2,
	ratio: 1.4,
	paint: vi.fn(() => () => {}),
	close: vi.fn(),
}))
vi.mock('#/lib/pdf-document', () => ({ openPdf: vi.fn(async () => pdf) }))

const att = (id: string, name: string, media_type: string) => ({
	id,
	name,
	media_type,
	size_bytes: 10,
	created_at: '2026-11-01T00:00:00Z',
})

const content = (type: string) =>
	vi.fn(
		async () =>
			new Response(new Blob(['bytes'], { type }), {
				status: 200,
				headers: { 'Content-Type': type },
			}),
	)

beforeEach(() => {
	api.setBaseUrl('http://api.test')
	setAuth({ accessToken: 'tok', isAuthenticated: true })
	URL.createObjectURL = vi.fn(() => 'blob:content')
	URL.revokeObjectURL = vi.fn()
})

afterEach(() => {
	cleanup()
	vi.unstubAllGlobals()
	clearAuth()
})

describe('DraftChips', () => {
	it('shows a thumbnail with a remove button, and a PDF chip with its name', () => {
		const onRemove = vi.fn()
		render(
			<DraftChips
				onRemove={onRemove}
				drafts={[
					{
						key: 'a',
						name: 'photo.png',
						mediaType: 'image/png',
						preview: 'blob:p',
						status: 'ready',
					},
					{
						key: 'b',
						name: 'rapport.pdf',
						mediaType: 'application/pdf',
						preview: null,
						status: 'uploading',
					},
				]}
			/>,
		)
		expect(screen.getByRole('img', { name: 'photo.png' })).toBeTruthy()
		expect(screen.getByText('rapport.pdf')).toBeTruthy()
		expect(screen.getByText('Envoi de rapport.pdf…')).toBeTruthy()
		fireEvent.click(screen.getByRole('button', { name: 'Retirer photo.png' }))
		expect(onRemove).toHaveBeenCalledWith('a')
	})

	it('says why a file was refused', () => {
		render(
			<DraftChips
				onRemove={() => {}}
				drafts={[
					{
						key: 'a',
						name: 'gros.pdf',
						mediaType: 'application/pdf',
						preview: null,
						status: 'failed',
						message: 'Fichier trop volumineux : 10 Mio au maximum.',
					},
				]}
			/>,
		)
		expect(
			screen
				.getByText('gros.pdf : Fichier trop volumineux : 10 Mio au maximum.')
				.getAttribute('role'),
		).toBe('alert')
	})
})

describe('MessageAttachments', () => {
	it('fetches an image with the bearer and opens it larger on click', async () => {
		const fetchMock = content('image/png')
		vi.stubGlobal('fetch', fetchMock)
		render(
			<MessageAttachments
				attachments={[att('att-1', 'photo.png', 'image/png')]}
			/>,
		)
		const thumb = await screen.findByRole('img', { name: 'photo.png' })
		expect(thumb.getAttribute('src')).toBe('blob:content')
		const [url, init] = fetchMock.mock.calls[0] as unknown as [URL, RequestInit]
		expect(String(url)).toContain('/api/v1/attachments/att-1/content')
		expect(String(url)).not.toContain('tok')
		expect((init.headers as Headers).get('Authorization')).toBe('Bearer tok')
		fireEvent.click(screen.getByRole('button', { name: 'Agrandir photo.png' }))
		expect(
			await screen.findByRole('dialog', { name: 'photo.png' }),
		).toBeTruthy()
	})

	it('previews a PDF in a side panel only when clicked', async () => {
		const fetchMock = content('application/pdf')
		vi.stubGlobal('fetch', fetchMock)
		render(
			<MessageAttachments
				attachments={[att('att-2', 'rapport.pdf', 'application/pdf')]}
			/>,
		)
		expect(fetchMock).not.toHaveBeenCalled()
		fireEvent.click(screen.getByRole('button', { name: 'Ouvrir rapport.pdf' }))
		expect(
			await screen.findByRole('dialog', { name: 'rapport.pdf' }),
		).toBeTruthy()
		expect(
			await screen.findAllByRole('img', { name: /^Page \d/ }),
		).toHaveLength(2)
		expect(screen.getByRole('img', { name: 'Page 1 sur 2' })).toBeTruthy()
		fireEvent.click(screen.getByRole('button', { name: 'Fermer' }))
		await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
		expect(pdf.close).toHaveBeenCalledOnce()
	})

	it('plays an audio file in its own card, fetched on the first click', async () => {
		const fetchMock = content('audio/mpeg')
		vi.stubGlobal('fetch', fetchMock)
		const pause = vi
			.spyOn(HTMLMediaElement.prototype, 'pause')
			.mockImplementation(() => {})
		const { container } = render(
			<MessageAttachments
				attachments={[att('att-3', 'point.mp3', 'audio/mpeg')]}
			/>,
		)
		expect(fetchMock).not.toHaveBeenCalled()
		fireEvent.click(screen.getByRole('button', { name: 'Écouter point.mp3' }))
		await waitFor(() =>
			expect(container.querySelector('audio')?.src).toBe('blob:content'),
		)
		const player = container.querySelector('audio') as HTMLAudioElement
		Object.defineProperty(player, 'duration', { value: 65 })
		fireEvent.durationChange(player)
		fireEvent.play(player)
		expect(screen.getByText('0:00 / 1:05')).toBeTruthy()

		fireEvent.change(
			screen.getByRole('slider', { name: 'Position dans point.mp3' }),
			{ target: { value: '30' } },
		)
		expect(player.currentTime).toBe(30)
		expect(screen.getByText('0:30 / 1:05')).toBeTruthy()

		fireEvent.click(
			screen.getByRole('button', { name: 'Mettre en pause point.mp3' }),
		)
		expect(pause).toHaveBeenCalledOnce()
		expect(screen.queryByRole('dialog')).toBeNull()
		pause.mockRestore()
	})

	it('plays a recording that does not tell its duration', async () => {
		vi.stubGlobal('fetch', content('audio/webm'))
		const { container } = render(
			<MessageAttachments
				attachments={[att('att-3', 'dictée.webm', 'audio/webm')]}
			/>,
		)
		fireEvent.click(screen.getByRole('button', { name: 'Écouter dictée.webm' }))
		await waitFor(() => expect(container.querySelector('audio')).toBeTruthy())
		const player = container.querySelector('audio') as HTMLAudioElement
		Object.defineProperty(player, 'duration', {
			value: Number.POSITIVE_INFINITY,
		})
		player.currentTime = 4
		fireEvent.durationChange(player)
		fireEvent.timeUpdate(player)
		expect(screen.getByText('0:04')).toBeTruthy()
		expect(screen.getByRole('slider').hasAttribute('disabled')).toBe(true)
	})

	it('says in the card when an audio file cannot be loaded', async () => {
		vi.stubGlobal(
			'fetch',
			vi.fn(async () => new Response('{}', { status: 404 })),
		)
		render(
			<MessageAttachments
				attachments={[att('att-3', 'point.mp3', 'audio/mpeg')]}
			/>,
		)
		fireEvent.click(screen.getByRole('button', { name: 'Écouter point.mp3' }))
		expect(
			await screen.findByText('Impossible de lire cet audio.'),
		).toBeTruthy()
	})

	it('plays a video in its own card, fetched on the first click', async () => {
		const fetchMock = content('video/mp4')
		vi.stubGlobal('fetch', fetchMock)
		render(
			<MessageAttachments
				attachments={[att('att-4', 'démo.mp4', 'video/mp4')]}
			/>,
		)
		expect(screen.getByText('démo.mp4')).toBeTruthy()
		expect(fetchMock).not.toHaveBeenCalled()
		fireEvent.click(screen.getByRole('button', { name: 'Lire démo.mp4' }))
		const player = await screen.findByLabelText('démo.mp4')
		expect(player.tagName).toBe('VIDEO')
		expect(player.getAttribute('src')).toBe('blob:content')
		expect(player.hasAttribute('controls')).toBe(true)
		expect(screen.queryByRole('dialog')).toBeNull()

		fireEvent.error(player)
		expect(screen.getByText('Impossible de lire cette vidéo.')).toBeTruthy()
	})

	it('says when a PDF cannot be loaded', async () => {
		vi.stubGlobal(
			'fetch',
			vi.fn(async () => new Response('{}', { status: 404 })),
		)
		render(
			<MessageAttachments
				attachments={[att('att-2', 'rapport.pdf', 'application/pdf')]}
			/>,
		)
		fireEvent.click(screen.getByRole('button', { name: 'Ouvrir rapport.pdf' }))
		expect(
			await screen.findByText("Impossible d'afficher ce document."),
		).toBeTruthy()
	})

	it('revokes the blob URL when unmounted', async () => {
		vi.stubGlobal('fetch', content('image/png'))
		const { unmount } = render(
			<MessageAttachments
				attachments={[att('att-1', 'photo.png', 'image/png')]}
			/>,
		)
		await screen.findByRole('img', { name: 'photo.png' })
		unmount()
		expect(URL.revokeObjectURL).toHaveBeenCalledWith('blob:content')
	})

	it('renders nothing without attachments', () => {
		const { container } = render(<MessageAttachments attachments={[]} />)
		expect(container.firstChild).toBeNull()
	})
})
