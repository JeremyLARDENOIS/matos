import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { renderAtPath } from '#/components/layout/test-router'
import { TranscriptPage } from '#/domain/transcripts/feature/transcript-page'
import { MAX_AUDIO_BYTES } from '#/domain/transcripts/transcript-import'
import { clearAuth } from '#/store/auth.store'
import { mockApi, withQueryClient } from '#/test-utils/api-mock'
import { pickOption } from '#/test-utils/select'

const VTT = `WEBVTT

00:00:01.000 --> 00:00:03.500
<v Alice>On livre vendredi.</v>

00:00:03.500 --> 00:00:05.000
<v Bob>Je prépare le devis.</v>
`

const PROJECTS = {
	items: [
		{
			project: {
				id: 'p1',
				name: 'Site vitrine',
				description: '',
				aliases: [],
				archived: false,
				created_at: '2026-11-01T00:00:00Z',
				updated_at: '2026-11-01T00:00:00Z',
				created_by: 'u',
				client: { id: 'cl1', name: 'Acme' },
			},
			open_cards: 0,
		},
	],
}

const run = (status: string, extra: Record<string, unknown> = {}) => ({
	id: 'r1',
	status,
	initiated_by: 'u',
	pipeline: [],
	created_at: '2026-12-01T00:00:00Z',
	...extra,
})

const card = (id: string, transcript: string, version = 3) => ({
	id,
	column: 'proposed',
	title: `Carte ${id}`,
	description: '',
	labels: [],
	acceptance_criteria: [],
	attachments: [],
	repositories: [],
	priority: 'normal',
	created_at: '2026-12-01T00:00:00Z',
	updated_at: '2026-12-01T00:00:00Z',
	created_by_subject: 'u',
	version,
	provenance: { transcript_id: transcript, start: 0, end: 1, quote: '' },
})

const BASE = { 'GET /api/v1/projects': PROJECTS }

const ACCEPTED = {
	status: 202,
	body: { transcript_id: 't1', run_id: 'r1' },
}

afterEach(() => {
	vi.unstubAllGlobals()
	clearAuth()
})

async function renderPage() {
	await renderAtPath(withQueryClient(<TranscriptPage />), '/')
}

const field = (name: string) => screen.getByLabelText(name) as HTMLInputElement

const slot = (label: string, input: 'Nom' | 'Rôle') =>
	within(screen.getByRole('group', { name: label })).getByLabelText(
		input,
	) as HTMLInputElement

const drop = (file: File) =>
	userEvent.upload(screen.getByLabelText(/Glisse un fichier ici/), file)

const press = (name: string) =>
	userEvent.click(screen.getByRole('button', { name }))

const calls = (fetchMock: ReturnType<typeof mockApi>, key: string) =>
	fetchMock.mock.calls.filter(([input, init]) => {
		const url = new URL(String(input))
		return (
			`${(init as RequestInit | undefined)?.method ?? 'GET'} ${url.pathname}` ===
			key
		)
	})

describe('TranscriptPage', () => {
	it('fills the text area and the title from a dropped .vtt', async () => {
		const fetchMock = mockApi(BASE)
		await renderPage()
		await userEvent.upload(
			screen.getByLabelText(/Glisse un fichier ici/),
			new File([VTT], 'point-lundi.vtt', { type: 'text/vtt' }),
		)
		await waitFor(() =>
			expect(field('Transcript').value).toBe(
				'Alice : On livre vendredi.\nBob : Je prépare le devis.',
			),
		)
		expect(field('Titre').value).toBe('point-lundi')
		expect(slot('Alice', 'Nom').value).toBe('Alice')
		expect(slot('Bob', 'Nom').value).toBe('Bob')
		expect(calls(fetchMock, 'POST /api/v1/transcripts')).toHaveLength(0)
	})

	it('waits for the click before transcribing, then gives one slot per voice', async () => {
		const fetchMock = mockApi({
			...BASE,
			'POST /api/v1/transcriptions': {
				text: 'Bonjour à tous. Salut. On commence.',
				model: 'voxtral',
				turns: [
					{ speaker: 'speaker_0', text: 'Bonjour à tous.' },
					{ speaker: 'speaker_1', text: 'Salut.' },
					{ speaker: 'speaker_0', text: 'On commence.' },
				],
			},
			'POST /api/v1/transcripts': ACCEPTED,
			'GET /api/v1/runs/r1': run('queued'),
		})
		const user = userEvent.setup()
		await renderPage()
		await drop(new File(['abc'], 'comité.mp3', { type: 'audio/mpeg' }))
		expect(calls(fetchMock, 'POST /api/v1/transcriptions')).toHaveLength(0)
		await press('Déposer le transcript')
		expect((await screen.findByRole('alert')).textContent).toContain(
			'Clique d’abord sur « Lancer la transcription »',
		)

		await press('Lancer la transcription')
		await waitFor(() =>
			expect(field('Transcript').value).toBe(
				'Intervenant 1 : Bonjour à tous.\nIntervenant 2 : Salut.\nIntervenant 1 : On commence.',
			),
		)
		expect(
			screen.getByText('transcrit par voxtral · 2 voix détectées'),
		).toBeTruthy()
		expect(screen.getByText('« Bonjour à tous. »')).toBeTruthy()

		await user.type(slot('Intervenant 1', 'Nom'), 'Alice Martin')
		await user.type(slot('Intervenant 1', 'Rôle'), 'CPO de Acme')
		expect(field('Transcript').value).toBe(
			'Alice Martin : Bonjour à tous.\nIntervenant 2 : Salut.\nAlice Martin : On commence.',
		)
		await press('Déposer le transcript')
		expect(await screen.findByText('En attente')).toBeTruthy()
		const [post] = calls(fetchMock, 'POST /api/v1/transcripts')
		expect(
			JSON.parse(String((post?.[1] as RequestInit | undefined)?.body)),
		).toMatchObject({
			title: 'comité',
			body: 'Alice Martin : Bonjour à tous.\nIntervenant 2 : Salut.\nAlice Martin : On commence.',
			participants: [{ name: 'Alice Martin', role: 'CPO de Acme' }],
		})
	})

	it('drops a waiting file without touching the typed text', async () => {
		const fetchMock = mockApi(BASE)
		const user = userEvent.setup()
		await renderPage()
		await user.type(field('Transcript'), 'Mes notes')
		await drop(new File(['abc'], 'comité.mp3', { type: 'audio/mpeg' }))
		await press('Retirer')
		expect(screen.queryByText('comité.mp3')).toBeNull()
		expect(field('Transcript').value).toBe('Mes notes')
		expect(calls(fetchMock, 'POST /api/v1/transcriptions')).toHaveLength(0)
	})

	it('adds and removes a participant by hand', async () => {
		mockApi(BASE)
		await renderPage()
		await press('Ajouter un participant')
		expect(document.activeElement).toBe(slot('Participant', 'Nom'))
		await press('Retirer Participant')
		expect(screen.queryByRole('group', { name: 'Participant' })).toBeNull()
	})

	it('keeps the text whole when the model does not separate voices', async () => {
		const fetchMock = mockApi({
			...BASE,
			'POST /api/v1/transcriptions': {
				text: 'Bonjour à tous',
				model: 'voxtral',
				turns: [],
			},
		})
		await renderPage()
		await userEvent.upload(
			screen.getByLabelText(/Glisse un fichier ici/),
			new File(['abc'], 'comité.mp3', { type: 'audio/mpeg' }),
		)
		await press('Lancer la transcription')
		await waitFor(() =>
			expect(field('Transcript').value).toBe('Bonjour à tous'),
		)
		expect(field('Titre').value).toBe('comité')
		expect(
			screen.getByText('transcrit par voxtral · voix non séparées'),
		).toBeTruthy()
		expect(calls(fetchMock, 'POST /api/v1/transcriptions')).toHaveLength(1)
	})

	it('tells which role to assign when no transcriber is configured', async () => {
		mockApi({
			...BASE,
			'POST /api/v1/transcriptions': {
				status: 409,
				body: { code: 'transcriber_not_configured', message: 'x', status: 409 },
			},
		})
		await renderPage()
		await userEvent.upload(
			screen.getByLabelText(/Glisse un fichier ici/),
			new File(['abc'], 'comité.mp3', { type: 'audio/mpeg' }),
		)
		await press('Lancer la transcription')
		expect((await screen.findByRole('alert')).textContent).toContain(
			'assigne le rôle Transcripteur',
		)
		expect(field('Transcript').value).toBe('')
	})

	it('reads a dropped PDF', async () => {
		const fetchMock = mockApi({
			...BASE,
			'POST /api/v1/documents/text': {
				text: 'Texte du PDF',
				model: 'ocr',
				pages: 2,
			},
		})
		await renderPage()
		await userEvent.upload(
			screen.getByLabelText(/Glisse un fichier ici/),
			new File(['%PDF'], 'compte-rendu.pdf', { type: 'application/pdf' }),
		)
		await press('Lire le PDF')
		await waitFor(() => expect(field('Transcript').value).toBe('Texte du PDF'))
		expect(field('Titre').value).toBe('compte-rendu')
		expect(calls(fetchMock, 'POST /api/v1/documents/text')).toHaveLength(1)
	})

	it('refuses a file over 25 MiB without a request', async () => {
		const fetchMock = mockApi(BASE)
		await renderPage()
		const big = new File(['a'], 'long.mp3', { type: 'audio/mpeg' })
		Object.defineProperty(big, 'size', { value: MAX_AUDIO_BYTES + 1 })
		await userEvent.upload(screen.getByLabelText(/Glisse un fichier ici/), big)
		expect((await screen.findByRole('alert')).textContent).toBe(
			'Le fichier dépasse 25 Mo.',
		)
		expect(calls(fetchMock, 'POST /api/v1/transcriptions')).toHaveLength(0)
	})

	it('posts the transcript with its optional fields then shows the run', async () => {
		const fetchMock = mockApi({
			...BASE,
			'POST /api/v1/transcripts': ACCEPTED,
			'GET /api/v1/runs/r1': run('queued'),
		})
		const user = userEvent.setup()
		await renderPage()
		await user.type(field('Titre'), 'Point lundi')
		await user.type(field('Transcript'), 'Alice : salut')
		await user.type(field('Date de la réunion (facultatif)'), '2026-12-01')
		await press('Ajouter un participant')
		await user.type(slot('Participant', 'Nom'), 'Alice')
		await user.type(slot('Participant', 'Rôle'), 'CPO, Acme')
		await pickOption(
			screen.getByLabelText('Projet (facultatif)'),
			'Site vitrine · Acme',
		)
		expect(calls(fetchMock, 'POST /api/v1/transcripts')).toHaveLength(0)
		await user.click(
			screen.getByRole('button', { name: 'Déposer le transcript' }),
		)
		expect(await screen.findByText('En attente')).toBeTruthy()
		const [post] = calls(fetchMock, 'POST /api/v1/transcripts')
		expect(
			JSON.parse(String((post?.[1] as RequestInit | undefined)?.body)),
		).toEqual({
			title: 'Point lundi',
			body: 'Alice : salut',
			meeting_date: '2026-12-01',
			participants: [{ name: 'Alice', role: 'CPO, Acme' }],
			project_id: 'p1',
			client_id: 'cl1',
		})
		const headers = new Headers((post?.[1] as RequestInit | undefined)?.headers)
		expect(headers.get('Idempotency-Key')).toBeTruthy()
	})

	it('does not submit without a title', async () => {
		const fetchMock = mockApi(BASE)
		const user = userEvent.setup()
		await renderPage()
		await user.type(field('Transcript'), 'Alice : salut')
		await user.click(
			screen.getByRole('button', { name: 'Déposer le transcript' }),
		)
		expect((await screen.findByRole('alert')).textContent).toBe(
			'Le titre est obligatoire.',
		)
		expect(calls(fetchMock, 'POST /api/v1/transcripts')).toHaveLength(0)
	})

	async function submitAndSucceed(extra: Record<string, unknown> = {}) {
		const fetchMock = mockApi({
			...BASE,
			'POST /api/v1/transcripts': ACCEPTED,
			'GET /api/v1/runs/r1': run('succeeded'),
			'GET /api/v1/cards': {
				items: [card('c1', 't1'), card('c2', 't2'), card('c3', 't1', 5)],
			},
			...extra,
		})
		const user = userEvent.setup()
		await renderPage()
		await user.type(field('Titre'), 'Point')
		await user.type(field('Transcript'), 'Alice : salut')
		await user.click(
			screen.getByRole('button', { name: 'Déposer le transcript' }),
		)
		await screen.findByText('Carte c1')
		return { fetchMock, user }
	}

	it('lists the proposed cards of this transcript only', async () => {
		await submitAndSucceed()
		expect(screen.getByText('Carte c3')).toBeTruthy()
		expect(screen.queryByText('Carte c2')).toBeNull()
		expect(
			screen.getByRole('link', { name: 'Carte c1' }).getAttribute('href'),
		).toBe('/tasks/c1')
	})

	it('accepts a proposed card into todo', async () => {
		const { fetchMock, user } = await submitAndSucceed({
			'POST /api/v1/cards/c1/move': { ...card('c1', 't1'), column: 'todo' },
		})
		await user.click(screen.getByRole('button', { name: 'Accepter Carte c1' }))
		await waitFor(() =>
			expect(calls(fetchMock, 'POST /api/v1/cards/c1/move')).toHaveLength(1),
		)
		const [move] = calls(fetchMock, 'POST /api/v1/cards/c1/move')
		expect(
			JSON.parse(String((move?.[1] as RequestInit | undefined)?.body)),
		).toEqual({
			to: 'todo',
			expected_version: 3,
		})
	})

	it('rejects a proposed card and refetches on a conflict', async () => {
		const { fetchMock, user } = await submitAndSucceed({
			'POST /api/v1/cards/c3/move': {
				status: 409,
				body: { code: 'conflict', message: 'x', status: 409 },
			},
		})
		const before = calls(fetchMock, 'GET /api/v1/cards').length
		await user.click(screen.getByRole('button', { name: 'Rejeter Carte c3' }))
		const [move] = await waitFor(() => {
			const found = calls(fetchMock, 'POST /api/v1/cards/c3/move')
			expect(found).toHaveLength(1)
			return found
		})
		expect(
			JSON.parse(String((move?.[1] as RequestInit | undefined)?.body)),
		).toEqual({
			to: 'rejected',
			expected_version: 5,
		})
		expect(await screen.findByText(/a changé entre-temps/)).toBeTruthy()
		await waitFor(() =>
			expect(calls(fetchMock, 'GET /api/v1/cards').length).toBeGreaterThan(
				before,
			),
		)
	})
})
