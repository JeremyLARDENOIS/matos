import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { OrganizationPage } from '#/domain/organization/feature/organization-page'
import { jsonBody } from '#/domain/tasks/test-fixtures'
import { clearAuth, setAuth } from '#/store/auth.store'
import { mockApi, withQueryClient } from '#/test-utils/api-mock'

const MIB = 1024 * 1024
const LIMIT = 'GET /api/v1/organization/attachment-limit'
const SET = 'PUT /api/v1/organization/attachment-limit'

function base64Url(value: string): string {
	return btoa(value).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '')
}

function token(roles: string[]): string {
	return `${base64Url('{"alg":"none"}')}.${base64Url(JSON.stringify({ realm_access: { roles } }))}.sig`
}

afterEach(() => {
	vi.unstubAllGlobals()
	clearAuth()
})

const open = () => render(withQueryClient(<OrganizationPage />))

describe('OrganizationPage', () => {
	it('shows the limit in MiB and saves a new one in bytes', async () => {
		const fetchMock = mockApi({
			[LIMIT]: { max_bytes: 10 * MIB },
			[SET]: { max_bytes: 25 * MIB },
		})
		setAuth({ accessToken: token(['matos-admin']) })
		open()
		const field = await screen.findByLabelText(
			'Taille maximale par fichier (Mio)',
		)
		await waitFor(() => expect((field as HTMLInputElement).value).toBe('10'))
		fireEvent.change(field, { target: { value: '25' } })
		fireEvent.click(screen.getByRole('button', { name: 'Enregistrer' }))
		await waitFor(() =>
			expect(
				jsonBody(fetchMock, 'PUT', '/api/v1/organization/attachment-limit'),
			).toEqual({
				max_bytes: 25 * MIB,
			}),
		)
		expect(await screen.findByText('Limite enregistrée')).toBeTruthy()
	})

	it('shows the value read-only to a member', async () => {
		mockApi({ [LIMIT]: { max_bytes: 10 * MIB } })
		setAuth({ accessToken: token([]) })
		open()
		expect(await screen.findByText('10 Mio')).toBeTruthy()
		expect(
			screen.queryByLabelText('Taille maximale par fichier (Mio)'),
		).toBeNull()
		expect(screen.queryByRole('button', { name: 'Enregistrer' })).toBeNull()
	})

	it('falls back on read-only when the server answers 403', async () => {
		mockApi({
			[LIMIT]: { max_bytes: 10 * MIB },
			[SET]: {
				status: 403,
				body: { code: 'forbidden', message: 'x', status: 403 },
			},
		})
		setAuth({ accessToken: token(['matos-admin']) })
		open()
		const field = await screen.findByLabelText(
			'Taille maximale par fichier (Mio)',
		)
		await waitFor(() => expect((field as HTMLInputElement).value).toBe('10'))
		fireEvent.change(field, { target: { value: '20' } })
		fireEvent.click(screen.getByRole('button', { name: 'Enregistrer' }))
		expect(
			await screen.findByText(
				'Seuls les administrateurs peuvent changer cette limite.',
			),
		).toBeTruthy()
		expect(screen.getByText('10 Mio')).toBeTruthy()
	})

	it('explains a refused value', async () => {
		mockApi({
			[LIMIT]: { max_bytes: 10 * MIB },
			[SET]: {
				status: 422,
				body: { code: 'invalid', message: 'x', status: 422 },
			},
		})
		setAuth({ accessToken: token(['matos-admin']) })
		open()
		const field = await screen.findByLabelText(
			'Taille maximale par fichier (Mio)',
		)
		await waitFor(() => expect((field as HTMLInputElement).value).toBe('10'))
		fireEvent.change(field, { target: { value: '999' } })
		fireEvent.click(screen.getByRole('button', { name: 'Enregistrer' }))
		expect(
			await screen.findByText(
				'Valeur refusée : elle doit rester au-dessus de 0 et sous le plafond du déploiement.',
			),
		).toBeTruthy()
	})
})
