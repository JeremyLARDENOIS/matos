import { screen } from '@testing-library/react'
import { describe, expect, it } from 'vitest'
import { BreadcrumbBar } from '#/components/layout/breadcrumb-bar'
import { renderAtPath } from '#/components/layout/test-router'

describe('BreadcrumbBar', () => {
	it('links the parent crumbs and marks the last one current', async () => {
		await renderAtPath(
			<BreadcrumbBar
				crumbs={[
					{ label: 'Tâches', to: '/tasks' },
					{ label: 'Revue sécurité quotidienne' },
				]}
			/>,
			'/tasks',
		)

		expect(
			screen.getByRole('link', { name: 'Tâches' }).getAttribute('href'),
		).toBe('/tasks')
		expect(
			screen
				.getByText('Revue sécurité quotidienne')
				.getAttribute('aria-current'),
		).toBe('page')
	})

	it('renders nothing on a top-level page', async () => {
		await renderAtPath(
			<BreadcrumbBar crumbs={[{ label: 'Tâches' }]} />,
			'/tasks',
		)

		expect(
			screen.queryByRole('navigation', { name: "Fil d'Ariane" }),
		).toBeNull()
	})

	it('wraps its crumbs on phones', async () => {
		await renderAtPath(
			<BreadcrumbBar
				crumbs={[
					{ label: 'Tâches', to: '/tasks' },
					{ label: 'Revue sécurité quotidienne' },
				]}
			/>,
			'/tasks',
		)

		const list = screen.getByRole('list')
		expect(list.className).toContain('flex-wrap')
		expect(list.className).toContain('md:flex-nowrap')
	})
})
