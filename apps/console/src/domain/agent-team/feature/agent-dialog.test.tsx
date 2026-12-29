import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { renderAtPath } from '#/components/layout/test-router'
import { AgentDialog } from '#/domain/agent-team/feature/agent-dialog'
import { clearAuth } from '#/store/auth.store'
import { mockApi, withQueryClient } from '#/test-utils/api-mock'
import { HARNESS_LIST } from '#/test-utils/harnesses'
import { DEV, teamRoutes } from '#/test-utils/team-agents'

const EXTRA = ['/tasks/nouvelle', '/agents/organigramme', '/agents/nouveau']

async function open(props: Partial<Parameters<typeof AgentDialog>[0]> = {}) {
	mockApi({
		...teamRoutes(DEV),
		'GET /api/v1/harnesses': HARNESS_LIST,
		'GET /api/v1/me/providers': { providers: [] },
		'GET /api/v1/providers': { providers: [] },
		'GET /api/v1/cards': { items: [] },
		'GET /api/v1/runs/active': { items: [] },
	})
	const { router } = await renderAtPath(
		withQueryClient(<AgentDialog agentId={DEV.id} {...props} />),
		`/agents/${DEV.id}`,
		EXTRA,
	)
	const dialog = await screen.findByRole('dialog', { name: DEV.name })
	await waitFor(() =>
		expect(
			within(dialog).getAllByRole('navigation', {
				name: "Sections de l'agent",
			}),
		).toHaveLength(2),
	)
	return { dialog, router }
}

describe('agent dialog', () => {
	afterEach(() => {
		vi.unstubAllGlobals()
		clearAuth()
	})

	it('holds the trail, the task link and the sections of the agent', async () => {
		const { dialog } = await open({ tab: 'skills' })
		const trail = within(dialog).getByRole('navigation', {
			name: "Fil d'Ariane",
		})
		expect(within(trail).getByText(DEV.name).getAttribute('aria-current')).toBe(
			'page',
		)
		expect(trail.previousElementSibling?.querySelector('svg')).toBeTruthy()
		expect(
			within(dialog)
				.getByRole('link', { name: 'Assigner une tâche' })
				.getAttribute('href'),
		).toBe(`/tasks/nouvelle?agent=${DEV.id}`)
		const sections = within(dialog).getAllByRole('link', {
			name: 'Compétences',
		})
		expect(sections[0]?.getAttribute('aria-current')).toBe('page')
	})

	it('goes back to the filtered list when closed', async () => {
		const { dialog, router } = await open({ filter: 'pause' })
		await userEvent.click(
			within(dialog).getByRole('button', { name: 'Fermer' }),
		)
		await waitFor(() => expect(router.state.location.pathname).toBe('/agents'))
		expect(router.state.location.search).toEqual({ filtre: 'pause' })
	})

	it('closes on Escape when nothing was changed', async () => {
		const { router } = await open()
		await userEvent.keyboard('{Escape}')
		await waitFor(() => expect(router.state.location.pathname).toBe('/agents'))
	})

	it('cancels a rename on Escape without closing', async () => {
		const user = userEvent.setup()
		const { dialog, router } = await open()
		await user.click(
			await within(dialog).findByRole('button', { name: "Renommer l'agent" }),
		)
		await user.keyboard('Autre{Escape}')
		expect(within(dialog).queryByLabelText("Nom de l'agent")).toBeNull()
		expect(router.state.location.pathname).toBe(`/agents/${DEV.id}`)
	})

	it('asks before dropping unsaved changes, and keeps them on demand', async () => {
		const user = userEvent.setup()
		const { dialog, router } = await open({
			tab: 'instructions',
			mode: 'editer',
		})
		const field = await within(dialog).findByRole('textbox', {
			name: 'Instructions',
		})
		await user.type(field, ' en plus')
		await user.keyboard('{Escape}')
		await user.click(
			await screen.findByRole('button', { name: 'Continuer à modifier' }),
		)
		await waitFor(() => expect(screen.queryByRole('alertdialog')).toBeNull())
		expect(router.state.location.pathname).toBe(`/agents/${DEV.id}`)
		expect((field as HTMLTextAreaElement).value).toContain('en plus')

		await user.keyboard('{Escape}')
		await user.click(await screen.findByRole('button', { name: 'Abandonner' }))
		await waitFor(() => expect(router.state.location.pathname).toBe('/agents'))
	})
})
