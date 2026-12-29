import { fireEvent, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'
import { AppRail } from '#/components/layout/app-rail'
import { NAV_SECTIONS } from '#/components/layout/nav-items'
import { renderAtPath } from '#/components/layout/test-router'
import { TooltipProvider } from '#/components/ui/tooltip'

function rail(
	overrides: Partial<Parameters<typeof AppRail>[0]> = {},
): Parameters<typeof AppRail>[0] {
	return {
		sections: NAV_SECTIONS,
		expanded: true,
		canExpand: true,
		onExpandedChange: vi.fn(),
		...overrides,
	}
}

async function renderRail(path: string, props = rail()) {
	await renderAtPath(
		<TooltipProvider>
			<AppRail {...props} />
		</TooltipProvider>,
		path,
	)
	return props
}

const DESTINATIONS = [
	'Tableau de bord',
	'Boîte de réception',
	'Conversations',
	'Transcripts',
	'Tâches',
	'Clients',
	'Projets',
	'Chantiers',
	'Routines',
	'Artifacts',
	'Agents',
	'Runners',
	'Compétences',
	'Modèles',
	'Sources',
	'Connecteurs',
	'GitHub',
	'Approbations',
	'Audit',
	'Métriques',
	'Réglages',
]

describe('AppRail', () => {
	it('links the dashboard to the home page', async () => {
		await renderRail('/')

		const home = screen.getByRole('link', { name: 'Tableau de bord' })
		expect(home.getAttribute('href')).toBe('/')
		expect(home.getAttribute('aria-current')).toBe('page')
	})

	it('does not mark the dashboard current on other pages', async () => {
		await renderRail('/tasks')

		expect(
			screen
				.getByRole('link', { name: 'Tableau de bord' })
				.getAttribute('aria-current'),
		).toBeNull()
		expect(
			screen
				.getByRole('link', { name: /^Tâches/ })
				.getAttribute('aria-current'),
		).toBe('page')
	})

	it('groups the destinations by verb', async () => {
		await renderRail('/agents')

		expect(
			screen.getByRole('navigation', { name: 'Navigation principale' }),
		).toBeTruthy()
		for (const section of [
			'Général',
			'Travailler',
			'Équipe',
			'Contexte',
			'Contrôler',
		]) {
			expect(screen.getByRole('list', { name: section })).toBeTruthy()
		}
		for (const label of DESTINATIONS) {
			expect(screen.getByRole('link', { name: label })).toBeTruthy()
		}
		expect(
			screen.getByRole('link', { name: 'Modèles' }).getAttribute('href'),
		).toBe('/settings/providers')
		expect(
			screen.getByRole('link', { name: 'Agents' }).getAttribute('aria-current'),
		).toBe('page')
	})

	it('opens the transcript drop from the work section', async () => {
		await renderRail('/transcripts/nouveau')

		const link = screen.getByRole('link', { name: 'Transcripts' })
		expect(link.getAttribute('href')).toBe('/transcripts/nouveau')
		expect(link.getAttribute('aria-current')).toBe('page')
		expect(
			screen.getByRole('list', { name: 'Travailler' }).contains(link),
		).toBe(true)
	})

	it('keeps the agent pages marked under Agents', async () => {
		await renderRail('/agents/organigramme')

		expect(
			screen.getByRole('link', { name: 'Agents' }).getAttribute('aria-current'),
		).toBe('page')
	})

	it('shows a count next to a destination', async () => {
		await renderRail('/', rail({ badges: { '/sources': 3 } }))

		const link = screen.getByRole('link', { name: /^Sources/ })
		expect(link.contains(screen.getByText('3'))).toBe(true)
	})

	it('shows the counts a human must act on in amber', async () => {
		await renderRail(
			'/',
			rail({ badges: { '/tasks': 4, '/approvals': 2, '/sources': 3 } }),
		)

		expect(screen.getByText('4').className).toContain(
			'text-signal-attention-ink',
		)
		expect(screen.getByText('2').className).toContain(
			'text-signal-attention-ink',
		)
		expect(screen.getByText('3').className).not.toContain(
			'text-signal-attention-ink',
		)
	})

	it('caps the count at 100+', async () => {
		await renderRail('/', rail({ badges: { '/sources': 100 } }))

		expect(screen.getByText('100+')).toBeTruthy()
	})

	it('shows the organization name, without a fake switcher', async () => {
		await renderRail('/', rail({ organization: 'Acme' }))

		expect(screen.getByText('Acme')).toBeTruthy()
		expect(screen.queryByRole('button', { name: /Acme/ })).toBeNull()
	})

	it('collapses to icons with an accessible name', async () => {
		await renderRail('/', rail({ expanded: false }))

		expect(
			screen.getByRole('link', { name: 'Agents' }).getAttribute('aria-label'),
		).toBe('Agents')
		expect(
			screen.getByRole('button', { name: 'Déplier la navigation' }),
		).toBeTruthy()
		expect(screen.queryByText('Travailler')?.className).toContain('sr-only')
	})

	it('toggles the expanded state', async () => {
		const props = await renderRail('/')

		await userEvent.click(
			screen.getByRole('button', { name: 'Réduire la navigation' }),
		)

		expect(props.onExpandedChange).toHaveBeenCalledWith(false)
	})

	it('hides the toggle when the screen is too narrow', async () => {
		await renderRail('/', rail({ canExpand: false }))

		expect(screen.queryByRole('button', { name: /navigation/ })).toBeNull()
	})

	it('renders the footer with the expanded state', async () => {
		await renderRail(
			'/',
			rail({
				expanded: false,
				footer: (expanded) => <p>{expanded ? 'large' : 'compact'}</p>,
			}),
		)

		expect(screen.getByText('compact')).toBeTruthy()
	})

	it('moves focus with the arrow keys across sections', async () => {
		await renderRail('/')
		const nav = screen.getByRole('navigation', {
			name: 'Navigation principale',
		})
		screen.getByRole('link', { name: 'Tableau de bord' }).focus()

		for (const label of DESTINATIONS.slice(1)) {
			fireEvent.keyDown(nav, { key: 'ArrowDown' })
			expect(document.activeElement).toBe(
				screen.getByRole('link', { name: label }),
			)
		}

		fireEvent.keyDown(nav, { key: 'ArrowDown' })
		expect(document.activeElement).toBe(
			screen.getByRole('link', { name: 'Tableau de bord' }),
		)

		fireEvent.keyDown(nav, { key: 'End' })
		expect(document.activeElement).toBe(
			screen.getByRole('link', { name: 'Réglages' }),
		)
	})

	it('offers the new task and search actions', async () => {
		const onNewTask = vi.fn()
		const onSearch = vi.fn()
		await renderRail('/', rail({ onNewTask, onSearch }))

		await userEvent.click(
			screen.getByRole('button', { name: 'Nouvelle tâche' }),
		)
		expect(onNewTask).toHaveBeenCalledOnce()
		await userEvent.click(
			screen.getByRole('button', { name: 'Rechercher (⌘K)' }),
		)
		expect(onSearch).toHaveBeenCalledOnce()
	})

	it('sums up the active agents in a card linking to the team', async () => {
		await renderRail(
			'/',
			rail({
				liveAgents: [
					{ id: 'dev', name: 'Exécutant', hue: 120 },
					{ id: 'doc', name: 'Rédacteur', hue: 280 },
				],
			}),
		)

		const card = screen.getByRole('link', { name: /2 agents actifs/ })
		expect(card.getAttribute('href')).toBe('/agents')
		expect(card.textContent).toContain('Exécutant, Rédacteur')
	})

	it('says when no agent is active', async () => {
		await renderRail('/')

		expect(screen.getByRole('link', { name: /Aucun agent actif/ })).toBeTruthy()
	})

	it('hides the agent card when collapsed', async () => {
		await renderRail(
			'/',
			rail({
				expanded: false,
				liveAgents: [{ id: 'dev', name: 'Exécutant', hue: 120 }],
			}),
		)

		expect(screen.queryByText(/agent actif/)).toBeNull()
	})

	it('renders a top bar with a menu button under 768px and opens the nav in a sheet', async () => {
		const user = userEvent.setup()
		await renderRail('/', rail({ mobile: true, expanded: false }))

		expect(document.querySelector('[data-mobile-bar]')).toBeTruthy()
		expect(document.querySelector('aside')).toBeNull()
		expect(screen.queryByRole('navigation')).toBeNull()

		await user.click(
			screen.getByRole('button', { name: 'Ouvrir la navigation' }),
		)

		expect(
			screen.getByRole('navigation', { name: 'Navigation principale' }),
		).toBeTruthy()
		expect(screen.getByRole('link', { name: 'Tâches' })).toBeTruthy()
	})

	it('closes the sheet after following a link and adds no horizontal overflow classes', async () => {
		const user = userEvent.setup()
		await renderRail('/', rail({ mobile: true }))
		const bar = document.querySelector('[data-mobile-bar]')

		await user.click(
			screen.getByRole('button', { name: 'Ouvrir la navigation' }),
		)
		await user.click(screen.getByRole('link', { name: 'Agents' }))

		expect(screen.queryByRole('navigation')).toBeNull()
		expect(bar?.className).not.toMatch(/overflow-x-(auto|scroll|visible)/)
	})
})
