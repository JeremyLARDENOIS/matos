import { screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, describe, expect, it, vi } from 'vitest'
import type { Schemas } from '#/api/api.client'
import { renderAtPath } from '#/components/layout/test-router'
import { NotificationSettingsSection } from '#/domain/identity/feature/notification-settings-section'
import { clearAuth } from '#/store/auth.store'
import { mockApi, withQueryClient } from '#/test-utils/api-mock'
import { expectNoAxeViolations } from '#/test-utils/axe'

const PATH = '/api/v1/me/notifications'

function settings(
	extra: Partial<Schemas.NotificationSettingsResponse> = {},
): Schemas.NotificationSettingsResponse {
	return {
		email: null,
		email_enabled: false,
		slack_user_id: null,
		slack_enabled: false,
		notify_approvals: true,
		notify_questions: true,
		notify_failed_runs: true,
		include_content: false,
		updated_at: null,
		...extra,
	}
}

async function open(routes: Parameters<typeof mockApi>[0]) {
	const fetchMock = mockApi(routes)
	await renderAtPath(withQueryClient(<NotificationSettingsSection />), '/')
	return fetchMock
}

function puts(fetchMock: ReturnType<typeof mockApi>) {
	return fetchMock.mock.calls
		.filter(([, init]) => init?.method === 'PUT')
		.map(([url, init]) => ({
			path: new URL(String(url)).pathname,
			body: JSON.parse(String(init?.body)),
		}))
}

const toggle = (name: string) => screen.getByRole('switch', { name })

afterEach(() => {
	vi.unstubAllGlobals()
	clearAuth()
})

describe('NotificationSettingsSection', () => {
	it('shows the saved settings with the content kept private by default', async () => {
		await open({
			[`GET ${PATH}`]: settings({
				email: 'claire@acme.test',
				email_enabled: true,
				notify_questions: false,
			}),
		})
		const email = (await screen.findByLabelText(
			'Adresse e-mail',
		)) as HTMLInputElement
		expect(email.value).toBe('claire@acme.test')
		expect(toggle('Recevoir par e-mail').getAttribute('aria-checked')).toBe(
			'true',
		)
		expect(toggle('Recevoir sur Slack').getAttribute('aria-checked')).toBe(
			'false',
		)
		expect(toggle('Validations').getAttribute('aria-checked')).toBe('true')
		expect(toggle("Questions d'agent").getAttribute('aria-checked')).toBe(
			'false',
		)
		expect(toggle('Runs échoués').getAttribute('aria-checked')).toBe('true')
		expect(toggle('Inclure le contenu').getAttribute('aria-checked')).toBe(
			'false',
		)
		expect(
			screen.getByText(/seuls le titre de la carte et un lien/),
		).toBeTruthy()
	})

	it('saves the Slack id, the toggles and the content choice', async () => {
		const user = userEvent.setup()
		const fetchMock = await open({
			[`GET ${PATH}`]: settings(),
			[`PUT ${PATH}`]: settings({
				slack_user_id: 'U0123ABCD',
				slack_enabled: true,
				include_content: true,
			}),
		})
		await user.type(
			await screen.findByLabelText('Identifiant Slack'),
			' U0123ABCD ',
		)
		await user.click(toggle('Recevoir sur Slack'))
		await user.click(toggle('Runs échoués'))
		await user.click(toggle('Inclure le contenu'))
		expect(
			screen.getByText(/quitteront Matos pour Slack ou ta messagerie/),
		).toBeTruthy()
		await user.click(
			screen.getByRole('button', { name: 'Enregistrer les notifications' }),
		)
		expect(await screen.findByText('Notifications enregistrées')).toBeTruthy()
		expect(puts(fetchMock)).toEqual([
			{
				path: PATH,
				body: {
					email: null,
					email_enabled: false,
					slack_user_id: 'U0123ABCD',
					slack_enabled: true,
					notify_approvals: true,
					notify_questions: true,
					notify_failed_runs: false,
					include_content: true,
				},
			},
		])
	})

	it('refuses an invalid Slack id or a channel without its address', async () => {
		const user = userEvent.setup()
		const fetchMock = await open({ [`GET ${PATH}`]: settings() })
		await user.type(
			await screen.findByLabelText('Identifiant Slack'),
			'C0123ABCD',
		)
		await user.click(toggle('Recevoir par e-mail'))
		await user.click(
			screen.getByRole('button', { name: 'Enregistrer les notifications' }),
		)
		expect(await screen.findByText(/Identifiant Slack invalide/)).toBeTruthy()
		expect(
			screen.getByText("Renseigne l'adresse pour activer l'e-mail."),
		).toBeTruthy()
		expect(puts(fetchMock)).toEqual([])
	})

	it('says when the server refuses the settings', async () => {
		const user = userEvent.setup()
		await open({
			[`GET ${PATH}`]: settings(),
			[`PUT ${PATH}`]: {
				status: 422,
				body: { code: 'invalid', message: 'invalid', status: 422 },
			},
		})
		await user.click(await screen.findByRole('switch', { name: 'Validations' }))
		await user.click(
			screen.getByRole('button', { name: 'Enregistrer les notifications' }),
		)
		await waitFor(() =>
			expect(screen.getByRole('alert').textContent).toContain(
				'Réglages refusés',
			),
		)
	})

	it('has no accessibility violation', async () => {
		await open({ [`GET ${PATH}`]: settings({ include_content: true }) })
		await screen.findByLabelText('Identifiant Slack')
		await expectNoAxeViolations(document.body)
	})

	it('shows a load error', async () => {
		await open({
			[`GET ${PATH}`]: {
				status: 500,
				body: { code: 'boom', message: 'boom', status: 500 },
			},
		})
		expect(
			await screen.findByText('Impossible de charger tes notifications.'),
		).toBeTruthy()
	})
})
