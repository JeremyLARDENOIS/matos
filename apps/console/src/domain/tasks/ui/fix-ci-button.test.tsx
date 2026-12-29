import { render, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { FixCiButton } from '#/domain/tasks/ui/fix-ci-button'
import { clearAuth } from '#/store/auth.store'
import { mockApi, withQueryClient } from '#/test-utils/api-mock'

afterEach(() => {
	vi.unstubAllGlobals()
	clearAuth()
})

describe('FixCiButton', () => {
	it('relaunches the agent on the failing checks and reports the started run', async () => {
		const fetchMock = mockApi({
			'POST /api/v1/cards/c1/fix-ci': {
				status: 202,
				body: {
					run_id: 'run-7',
					model: null,
					pull_request: 'https://github.com/acme/web/pull/12',
				},
			},
		})
		const onStarted = vi.fn()
		const onError = vi.fn()
		render(
			withQueryClient(
				<FixCiButton cardId="c1" onStarted={onStarted} onError={onError} />,
			),
		)

		await userEvent.click(
			screen.getByRole('button', { name: 'Corriger la CI' }),
		)

		await waitFor(() => expect(onStarted).toHaveBeenCalledWith('run-7'))
		expect(onError).not.toHaveBeenCalled()
		expect(fetchMock).toHaveBeenCalledTimes(1)
	})

	it('says when no check fails on the pull request', async () => {
		mockApi({
			'POST /api/v1/cards/c1/fix-ci': {
				status: 422,
				body: {
					code: 'no_failing_check',
					status: 422,
					message: 'no check fails on the pull request of the card',
				},
			},
		})
		const onStarted = vi.fn()
		const onError = vi.fn()
		render(
			withQueryClient(
				<FixCiButton cardId="c1" onStarted={onStarted} onError={onError} />,
			),
		)

		await userEvent.click(
			screen.getByRole('button', { name: 'Corriger la CI' }),
		)

		await waitFor(() =>
			expect(onError).toHaveBeenCalledWith(
				"Aucun check n'échoue sur la pull request.",
			),
		)
		expect(onStarted).not.toHaveBeenCalled()
	})
})
