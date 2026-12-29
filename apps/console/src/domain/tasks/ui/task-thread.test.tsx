import { cleanup, fireEvent, render, screen } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { Thread, ThreadMessage } from '#/domain/tasks/ui/task-thread'

afterEach(cleanup)

const speaker = { kind: 'human', name: 'Moi', mine: true } as const
const at = '2026-11-01T10:00:00Z'

const message = (props: Partial<Parameters<typeof ThreadMessage>[0]> = {}) =>
	render(
		<Thread>
			<ThreadMessage speaker={speaker} body="Bonjour" at={at} {...props} />
		</Thread>,
	)

describe('ThreadMessage delivery', () => {
	it('dims a pending message and says it is being sent', () => {
		message({ delivery: 'pending' })
		expect(screen.getByText('Envoi…')).toBeTruthy()
		expect(screen.getByRole('listitem').className).toContain('opacity-60')
	})

	it('offers to retry or discard a failed message', () => {
		const onRetry = vi.fn()
		const onDiscard = vi.fn()
		message({ delivery: 'failed', queued: true, onRetry, onDiscard })
		expect(screen.getByText('Non envoyé')).toBeTruthy()
		expect(screen.queryByText(/En file/)).toBeNull()
		fireEvent.click(screen.getByRole('button', { name: 'Réessayer' }))
		fireEvent.click(screen.getByRole('button', { name: 'Supprimer' }))
		expect(onRetry).toHaveBeenCalledOnce()
		expect(onDiscard).toHaveBeenCalledOnce()
	})

	it('lets a queued message be sent now, and offers it only when queued', () => {
		const onSendNow = vi.fn()
		message({ queued: true, onSendNow })
		fireEvent.click(screen.getByRole('button', { name: 'Envoyer maintenant' }))
		expect(onSendNow).toHaveBeenCalledOnce()
		cleanup()
		message({ queued: false, onSendNow })
		expect(
			screen.queryByRole('button', { name: 'Envoyer maintenant' }),
		).toBeNull()
	})

	it('marks a queued message', () => {
		message({ queued: true })
		expect(
			screen.getByText("En file : l'agent le lira à la fin de son tour"),
		).toBeTruthy()
	})

	it('shows nothing extra for a sent message', () => {
		message()
		expect(screen.queryByText('Envoi…')).toBeNull()
		expect(screen.queryByText(/En file/)).toBeNull()
		expect(screen.queryByRole('button', { name: 'Réessayer' })).toBeNull()
	})
})

describe('ThreadMessage attachments', () => {
	it('lists the attachments under the text', () => {
		vi.stubGlobal(
			'fetch',
			vi.fn(async () => new Response(new Blob(['x']), { status: 200 })),
		)
		message({
			attachments: [
				{
					id: 'att-1',
					name: 'rapport.pdf',
					media_type: 'application/pdf',
					size_bytes: 3,
					created_at: at,
				},
			],
		})
		expect(
			screen.getByRole('button', { name: 'Ouvrir rapport.pdf' }),
		).toBeTruthy()
		vi.unstubAllGlobals()
	})

	it('hides them while the message is not delivered', () => {
		message({
			delivery: 'pending',
			attachments: [
				{
					id: 'att-1',
					name: 'rapport.pdf',
					media_type: 'application/pdf',
					size_bytes: 3,
					created_at: at,
				},
			],
		})
		expect(screen.queryByRole('list', { name: 'Pièces jointes' })).toBeNull()
	})
})

describe('ThreadMessage formatting', () => {
	it('draws a fenced block as code, without its marks', () => {
		message({ body: 'Reçu :\n\n```json\n{\n  "domain": "a.fr"\n}\n```' })
		expect(screen.getByText('json').tagName).toBe('FIGCAPTION')
		const code = document.querySelector('pre code')
		expect(code?.textContent).toBe('{\n  "domain": "a.fr"\n}')
		expect(document.body.textContent).not.toContain('```')
	})
})
