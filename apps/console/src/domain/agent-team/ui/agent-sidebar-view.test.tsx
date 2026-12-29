import { screen, within } from '@testing-library/react'
import { describe, expect, it } from 'vitest'
import { renderAtPath } from '#/components/layout/test-router'
import { AGENT_TABS } from '#/domain/agent-team/agent-tabs'
import { AgentSidebarView } from '#/domain/agent-team/ui/agent-sidebar-view'

describe('agent sidebar', () => {
	it('lists every section in order with the active one marked', async () => {
		await renderAtPath(
			<AgentSidebarView agentId="a-dev" active="skills" />,
			'/agents/a-dev/skills',
		)
		const nav = screen.getByRole('navigation', { name: "Sections de l'agent" })
		const links = within(nav).getAllByRole('link')
		expect(links.map((link) => link.textContent)).toEqual([
			...AGENT_TABS.map((tab) => tab.label),
			'Audit →',
		])
		expect(
			links
				.filter((link) => link.getAttribute('aria-current') === 'page')
				.map((link) => link.textContent),
		).toEqual(['Compétences'])
		expect(links.at(-1)?.getAttribute('href')).toBe('/audit/runs')
	})

	it('marks the overview when the path names no section', async () => {
		await renderAtPath(
			<AgentSidebarView agentId="a-dev" active="overview" />,
			'/agents/a-dev',
		)
		expect(
			screen
				.getByRole('link', { name: "Vue d'ensemble" })
				.getAttribute('aria-current'),
		).toBe('page')
	})
})
