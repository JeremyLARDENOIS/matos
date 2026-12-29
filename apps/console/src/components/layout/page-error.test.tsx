import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import {
	createMemoryHistory,
	createRootRoute,
	createRoute,
	createRouter,
	Outlet,
	RouterProvider,
} from '@tanstack/react-router'
import { fireEvent, render, screen } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { PageError } from '#/components/layout/page-error'

describe('PageError', () => {
	beforeEach(() => {
		vi.spyOn(console, 'error').mockImplementation(() => undefined)
		vi.spyOn(console, 'warn').mockImplementation(() => undefined)
	})

	afterEach(() => {
		vi.restoreAllMocks()
	})

	it('keeps the layout, says what failed and loads the page again', async () => {
		const client = new QueryClient()
		client.setQueryData(['broken'], true)
		const rootRoute = createRootRoute({
			component: () => (
				<>
					<nav>Menu</nav>
					<Outlet />
				</>
			),
		})
		const router = createRouter({
			routeTree: rootRoute.addChildren([
				createRoute({
					getParentRoute: () => rootRoute,
					path: '/',
					component: () => {
						if (client.getQueryData(['broken'])) throw new Error('boum')
						return <p>Page chargée</p>
					},
				}),
			]),
			history: createMemoryHistory({ initialEntries: ['/'] }),
			defaultErrorComponent: PageError,
		})
		await router.load()
		render(
			<QueryClientProvider client={client}>
				<RouterProvider router={router} />
			</QueryClientProvider>,
		)

		expect((await screen.findByRole('alert')).textContent).toContain('boum')
		expect(screen.getByText('Menu')).toBeTruthy()

		fireEvent.click(screen.getByRole('button', { name: 'Réessayer' }))

		expect(await screen.findByText('Page chargée')).toBeTruthy()
		expect(screen.queryByRole('alert')).toBeNull()
	})
})
