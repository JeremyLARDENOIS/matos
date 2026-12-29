import { describe, expect, it } from 'vitest'
import { breadcrumbs, type EntityNames } from '#/components/layout/breadcrumbs'

const NAMES: EntityNames = {
	source: (id) => (id === 's-1' ? 'Pièces Chatwoot' : undefined),
	routine: (id) => (id === 'r-1' ? 'Revue hebdomadaire' : undefined),
	artifact: (id) => (id === 'art-1' ? 'Audit sécurité' : undefined),
}

describe('breadcrumbs', () => {
	it('names the dashboard on the home page', () => {
		expect(breadcrumbs('/')).toEqual([{ label: 'Tableau de bord' }])
	})

	it('names the organization settings page', () => {
		expect(breadcrumbs('/settings/organization')).toEqual([
			{ label: 'Réglages' },
		])
	})

	it('shows a section page alone, tabs included', () => {
		expect(breadcrumbs('/tasks')).toEqual([{ label: 'Tâches' }])
		expect(breadcrumbs('/audit/runs')).toEqual([{ label: 'Audit' }])
		expect(breadcrumbs('/worksites')).toEqual([{ label: 'Chantiers' }])
		expect(breadcrumbs('/runners')).toEqual([{ label: 'Runners' }])
		expect(breadcrumbs('/transcripts/nouveau')).toEqual([
			{ label: 'Transcripts' },
		])
		expect(breadcrumbs('/agents/organigramme')).toEqual([{ label: 'Agents' }])
	})

	it('stays on the list for an agent and its creation, both dialogs', () => {
		expect(breadcrumbs('/agents/dev/skills')).toEqual([{ label: 'Agents' }])
		expect(breadcrumbs('/agents/nouveau')).toEqual([{ label: 'Agents' }])
	})

	it('leaves the way back to the task page itself', () => {
		expect(breadcrumbs('/tasks/6f1c2a90-1111-4000-8000-000000000001')).toEqual([
			{ label: 'Tâches' },
		])
	})

	it('names sources and routines from the lookup', () => {
		expect(breadcrumbs('/sources/s-1/evenements', NAMES)).toEqual([
			{ label: 'Sources', to: '/sources' },
			{ label: 'Pièces Chatwoot' },
		])
		expect(breadcrumbs('/sources/s-2', NAMES)[1]?.label).toBe('s-2')
		expect(breadcrumbs('/routines/r-1/executions', NAMES)).toEqual([
			{ label: 'Routines', to: '/routines' },
			{ label: 'Revue hebdomadaire' },
		])
		expect(breadcrumbs('/routines/r-2', NAMES)[1]?.label).toBe('r-2')
	})

	it('names an artifact by its title once loaded', () => {
		expect(breadcrumbs('/artifacts/art-1', NAMES)).toEqual([
			{ label: 'Artifacts', to: '/artifacts' },
			{ label: 'Audit sécurité' },
		])
		expect(
			breadcrumbs('/artifacts/0a1b2c3d-0000-4000-8000-000000000000')[1]?.label,
		).toBe('0a1b2c3d')
	})

	it('names the creation pages', () => {
		expect(breadcrumbs('/routines/nouvelle')[1]?.label).toBe('Nouvelle routine')
		expect(breadcrumbs('/sources/nouvelle')[1]?.label).toBe('Nouvelle source')
		expect(breadcrumbs('/tasks/nouvelle')).toEqual([
			{ label: 'Tâches', to: '/tasks' },
			{ label: 'Nouvelle tâche' },
		])
	})

	it('keeps an unknown id as written', () => {
		expect(breadcrumbs('/sources/abc%20123', NAMES)[1]?.label).toBe('abc 123')
	})
})
