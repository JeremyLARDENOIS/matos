import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { api } from '#/api'
import type { Schemas } from '#/api/api.client'
import { renderAtPath } from '#/components/layout/test-router'
import { ChatPage } from '#/domain/chat/feature/chat-page'
import {
	createTestClient,
	json,
	openSse,
	sseEvent,
} from '#/domain/chat/test-utils'
import { clearAuth, setAuth } from '#/store/auth.store'

const NOW = '2026-12-01T10:00:00Z'

const summary = (
	extra: Partial<Schemas.ConversationSummaryResponse> = {},
): Schemas.ConversationSummaryResponse => ({
	id: 'c1',
	title: 'Ajoute un README',
	model: 'claude-sonnet-5-5',
	repositories: [],
	input_tokens: 1200,
	output_tokens: 300,
	cost_micros: 0,
	full: false,
	archived: false,
	created_at: NOW,
	updated_at: NOW,
	...extra,
})

const message = (
	extra: Partial<Schemas.MessageResponse> & { id: string; seq: number },
): Schemas.MessageResponse => ({
	role: 'user',
	text: '',
	tool_calls: [],
	cards: [],
	attachments: [],
	status: 'complete',
	created_at: NOW,
	...extra,
})

const card = (column: Schemas.ColumnDto, version = 7) => ({
	card: {
		id: 'k1',
		title: 'Ajouter un README',
		description: '',
		column,
		created_by_subject: 'ada',
		acceptance_criteria: [],
		labels: [],
		repositories: [],
		attachments: [],
		priority: 'normal',
		version,
		created_at: NOW,
		updated_at: NOW,
	},
	comments: [],
	runs: [],
})

type Route = (init: RequestInit) => Response | Promise<Response>

vi.mock('#/lib/pdf-document', () => ({
	openPdf: vi.fn(async () => ({
		pages: 1,
		ratio: 1.4,
		paint: () => () => {},
		close: () => {},
	})),
}))

describe('ChatPage', () => {
	const fetchMock = vi.fn()
	let harness: ReturnType<typeof createTestClient>

	function serve(table: Record<string, Route>) {
		fetchMock.mockImplementation((url: URL | string, init?: RequestInit) => {
			const path = new URL(String(url)).pathname
			const key = `${init?.method ?? 'GET'} ${path}`
			const route = table[key]
			if (!route) {
				return Promise.resolve(
					json(404, { code: 'not_found', message: key, status: 404 }),
				)
			}
			return Promise.resolve(route(init ?? {}))
		})
	}

	async function renderPage() {
		return renderAtPath(
			<harness.Provider>
				<ChatPage conversationId="c1" />
			</harness.Provider>,
			'/chat/c1',
			['/chat/$conversationId'],
		)
	}

	const conversation = (messages: Array<Schemas.MessageResponse>, extra = {}) =>
		({
			'GET /api/v1/conversations/c1': () =>
				json(200, { conversation: summary(extra), messages }),
		}) satisfies Record<string, Route>

	beforeEach(() => {
		harness = createTestClient()
		api.setBaseUrl('http://api.test')
		vi.stubGlobal('fetch', fetchMock)
		setAuth({ accessToken: 'tok', isAuthenticated: true })
	})

	afterEach(() => {
		fetchMock.mockReset()
		vi.unstubAllGlobals()
		clearAuth()
		harness.client.clear()
	})

	it('formats the answers of the Capitaine and leaves the member text as typed', async () => {
		serve(
			conversation([
				message({ id: 'm1', seq: 1, text: 'Un **résumé**' }),
				message({
					id: 'm2',
					seq: 2,
					role: 'assistant',
					text: '**Format**\n- 1 jour\n- 8 participants',
				}),
			]),
		)
		await renderPage()
		expect(await screen.findByText('Un **résumé**')).toBeTruthy()
		expect(screen.getByText('Format').tagName).toBe('STRONG')
		expect(screen.getByText('1 jour').closest('ul')).toBeTruthy()
		expect(screen.queryByText(/\*\*Format/)).toBeNull()
	})

	it('previews a document beside the conversation, from the reading or the attachment', async () => {
		vi.stubGlobal('matchMedia', (query: string) => ({
			matches: query === '(min-width: 1024px)',
			addEventListener: vi.fn(),
			removeEventListener: vi.fn(),
		}))
		const devis = {
			id: 'f1',
			name: 'devis.pdf',
			media_type: 'application/pdf',
			size_bytes: 10,
			created_at: NOW,
		}
		serve({
			...conversation([
				message({ id: 'm1', seq: 1, text: 'Résume', attachments: [devis] }),
				message({
					id: 'm2',
					seq: 2,
					role: 'assistant',
					text: 'Voilà',
					tool_calls: [
						{
							name: 'read_document',
							arguments: '{"document":1}',
							succeeded: true,
							latency_ms: 900,
							summary: 'devis.pdf, 2 page(s), partie 1/1, lu par mistral-ocr',
						},
					],
				}),
			]),
			'GET /api/v1/attachments/f1/content': () =>
				new Response('%PDF-', {
					headers: { 'Content-Type': 'application/pdf' },
				}),
		})
		await renderPage()
		const user = userEvent.setup()
		const reading = await screen.findByRole('button', {
			name: /2 pages lues/,
		})

		await user.click(reading)
		const panel = await screen.findByRole('complementary', {
			name: 'Aperçu de devis.pdf',
		})
		expect(
			await within(panel).findByRole('img', { name: 'Page 1 sur 1' }),
		).toBeTruthy()
		expect(screen.queryByRole('dialog')).toBeNull()
		expect(screen.getByLabelText('Message au Capitaine')).toBeTruthy()

		await user.keyboard('{Escape}')
		expect(screen.queryByRole('complementary')).toBeNull()
		expect(document.activeElement).toBe(reading)

		await user.click(screen.getByRole('button', { name: 'Ouvrir devis.pdf' }))
		expect(await screen.findByRole('complementary')).toBeTruthy()
	})

	it('keeps a recording in its card and shows its transcription as plain text', async () => {
		serve(
			conversation([
				message({
					id: 'm1',
					seq: 1,
					text: 'Résume',
					attachments: [
						{
							id: 'f1',
							name: 'point.mp3',
							media_type: 'audio/mpeg',
							size_bytes: 10,
							created_at: NOW,
						},
					],
				}),
				message({
					id: 'm2',
					seq: 2,
					role: 'assistant',
					text: 'Voilà',
					tool_calls: [
						{
							name: 'read_document',
							arguments: '{"document":1}',
							succeeded: true,
							latency_ms: 4200,
							summary:
								'point.mp3, 2 voix, partie 1/1, transcrit par voxtral-mini-latest',
						},
					],
				}),
			]),
		)
		await renderPage()
		const reading = await screen.findByText(/^2 voix/)
		expect(reading.closest('button')).toBeNull()
		expect(
			screen.getByRole('button', { name: 'Écouter point.mp3' }),
		).toBeTruthy()
	})

	it('takes a repository out of the conversation', async () => {
		let repositories = ['acme/web', 'acme/api']
		let sent: unknown
		serve({
			'GET /api/v1/conversations/c1': () =>
				json(200, { conversation: summary({ repositories }), messages: [] }),
			'PATCH /api/v1/conversations/c1': (init) => {
				sent = JSON.parse(String(init.body))
				repositories = ['acme/api']
				return json(200, summary({ repositories }))
			},
		})
		await renderPage()
		const user = userEvent.setup()

		await user.click(
			await screen.findByRole('button', { name: 'Retirer acme/web' }),
		)

		await waitFor(() => expect(sent).toEqual({ repositories: ['acme/api'] }))
		await waitFor(() =>
			expect(
				screen.queryByRole('button', { name: 'Retirer acme/web' }),
			).toBeNull(),
		)
		expect(
			screen.getByRole('button', { name: 'Retirer acme/api' }),
		).toBeTruthy()
	})

	it('sends a PDF with the message, then shows it above the text', async () => {
		let sent: unknown
		let stored = false
		const devis = {
			id: 'f1',
			name: 'devis.pdf',
			media_type: 'application/pdf',
			size_bytes: 10,
			created_at: NOW,
		}
		serve({
			'GET /api/v1/conversations/c1': () =>
				json(200, {
					conversation: summary(),
					messages: stored
						? [
								message({
									id: 'm1',
									seq: 1,
									text: 'Résume ce devis',
									attachments: [devis],
								}),
								message({
									id: 'm2',
									seq: 2,
									role: 'assistant',
									text: 'Total : 4 200 €',
									tool_calls: [
										{
											name: 'read_document',
											arguments: '{"document":1}',
											succeeded: true,
											latency_ms: 900,
											summary:
												'devis.pdf, 2 page(s), partie 1/1, lu par mistral-ocr-latest',
										},
									],
								}),
							]
						: [],
				}),
			'POST /api/v1/attachments': () => json(201, devis),
			'POST /api/v1/conversations/c1/messages': (init) => {
				sent = JSON.parse(String(init.body))
				stored = true
				const feed = openSse()
				feed.close()
				return feed.response
			},
		})
		await renderPage()
		const user = userEvent.setup()

		await user.type(
			await screen.findByLabelText('Message au Capitaine'),
			'Résume ce devis',
		)
		await user.upload(screen.getByLabelText('Choisir des fichiers'), [
			new File(['%PDF-'], 'devis.pdf', { type: 'application/pdf' }),
		])
		await user.click(screen.getByRole('button', { name: 'Envoyer' }))

		await waitFor(() =>
			expect(sent).toEqual({
				message: 'Résume ce devis',
				attachment_ids: ['f1'],
			}),
		)
		expect(
			await screen.findByText('2 pages lues · Mistral Ocr Latest · 0,9 s'),
		).toBeTruthy()
		expect(screen.queryByText('{"document":1}')).toBeNull()
		expect(
			screen.getByRole('button', { name: 'Ouvrir devis.pdf' }),
		).toBeTruthy()
		expect(
			screen.queryByRole('button', { name: 'Retirer devis.pdf' }),
		).toBeNull()
	})

	it('streams the first answer as it arrives, then shows the stored message', async () => {
		let feed: ReturnType<typeof openSse> | undefined
		let stored = false
		serve({
			'GET /api/v1/conversations/c1': () =>
				json(200, {
					conversation: summary(),
					messages: stored
						? [
								message({ id: 'm1', seq: 1, text: 'Bonjour' }),
								message({
									id: 'm2',
									seq: 2,
									role: 'assistant',
									text: 'Bonjour Ada',
								}),
							]
						: [message({ id: 'm1', seq: 1, text: 'Bonjour' })],
				}),
			'POST /api/v1/conversations/c1/messages': (init) => {
				feed = openSse(init.signal as AbortSignal)
				return feed.response
			},
		})
		await renderPage()

		await waitFor(() => expect(feed).toBeDefined())
		feed?.push(sseEvent('delta', { text: 'Bon' }))
		expect(await screen.findByText('Bon')).toBeTruthy()
		feed?.push(sseEvent('delta', { text: 'jour' }))
		expect(await screen.findByText('Bonjour')).toBeTruthy()

		stored = true
		feed?.push(
			sseEvent('done', {
				status: 'complete',
				usage: { input_tokens: 1, output_tokens: 1, cost_micros: 0 },
			}),
		)
		feed?.close()
		expect(await screen.findByText('Bonjour Ada')).toBeTruthy()
		const [, init] = fetchMock.mock.calls.find(([url]) =>
			new URL(String(url)).pathname.endsWith('/messages'),
		) as [string, RequestInit]
		expect(new Headers(init.headers).get('Accept')).toBe('text/event-stream')
		expect(new Headers(init.headers).get('Authorization')).toBe('Bearer tok')
	})

	it('renders tool and card events and accepts the card with its version', async () => {
		let moved: unknown
		let column: Schemas.ColumnDto = 'proposed'
		let feed: ReturnType<typeof openSse> | undefined
		serve({
			...conversation([message({ id: 'm1', seq: 1, text: 'Propose' })]),
			'POST /api/v1/conversations/c1/messages': (init) => {
				feed = openSse(init.signal as AbortSignal)
				return feed.response
			},
			'GET /api/v1/cards/k1': () => json(200, card(column)),
			'POST /api/v1/cards/k1/move': (init) => {
				moved = JSON.parse(String(init.body))
				column = 'todo'
				return json(200, card('todo', 8).card)
			},
		})
		await renderPage()
		await waitFor(() => expect(feed).toBeDefined())

		feed?.push(
			sseEvent('tool', {
				phase: 'start',
				id: 't1',
				name: 'propose_card',
				arguments: '{}',
			}),
		)
		expect(await screen.findByText('Propose une carte…')).toBeTruthy()
		feed?.push(
			sseEvent('tool', {
				phase: 'end',
				id: 't1',
				name: 'propose_card',
				succeeded: true,
				latency_ms: 5,
				summary: 'ok',
			}),
		)
		expect(await screen.findByText('A proposé une carte')).toBeTruthy()
		feed?.push(sseEvent('card', { card_id: 'k1', title: 'Ajouter un README' }))

		const list = await screen.findByRole('list', { name: 'Cartes proposées' })
		const user = userEvent.setup()
		await user.click(
			await within(list).findByRole('button', { name: 'Accepter' }),
		)

		await waitFor(() =>
			expect(moved).toEqual({ to: 'todo', expected_version: 7 }),
		)
		expect(
			within(list)
				.getByRole('link', { name: 'Ajouter un README' })
				.getAttribute('href'),
		).toBe('/tasks/k1')
	})

	it('shows the French message of an error event', async () => {
		serve({
			...conversation([message({ id: 'm1', seq: 1, text: 'Salut' })]),
			'POST /api/v1/conversations/c1/messages': () => {
				const feed = openSse()
				feed.push(
					sseEvent('error', { code: 'budget_spent', message: 'budget' }),
				)
				feed.close()
				return feed.response
			},
		})
		await renderPage()

		expect(await screen.findByText(/Le budget est dépensé/)).toBeTruthy()
	})

	it.each([
		['turn_in_progress', /répond déjà/],
		['captain_not_configured', /Paramètres › Modèles/],
	])('shows the French message of a 409 %s', async (code, expected) => {
		serve({
			...conversation([message({ id: 'm1', seq: 1, text: 'Salut' })]),
			'POST /api/v1/conversations/c1/messages': () =>
				json(409, { code, status: 409, message: 'x' }),
		})
		await renderPage()

		expect(await screen.findByText(expected)).toBeTruthy()
	})

	it('disables the composer while streaming and stop aborts the request', async () => {
		let signal: AbortSignal | undefined
		serve({
			...conversation([message({ id: 'm1', seq: 1, text: 'Salut' })]),
			'POST /api/v1/conversations/c1/messages': (init) => {
				signal = init.signal as AbortSignal
				return openSse(signal).response
			},
		})
		await renderPage()
		const user = userEvent.setup()

		await user.click(await screen.findByRole('button', { name: 'Arrêter' }))

		expect(signal?.aborted).toBe(true)
		await waitFor(() =>
			expect(screen.queryByRole('button', { name: 'Arrêter' })).toBeNull(),
		)
	})

	it('keeps the send button disabled while a turn streams', async () => {
		serve({
			...conversation([message({ id: 'm1', seq: 1, text: 'Salut' })]),
			'POST /api/v1/conversations/c1/messages': (init) =>
				openSse(init.signal as AbortSignal).response,
		})
		await renderPage()
		await screen.findByRole('button', { name: 'Arrêter' })
		const user = userEvent.setup()

		await user.type(screen.getByLabelText('Message au Capitaine'), 'suite')

		expect(
			(screen.getByRole('button', { name: 'Envoyer' }) as HTMLButtonElement)
				.disabled,
		).toBe(true)
	})
})
