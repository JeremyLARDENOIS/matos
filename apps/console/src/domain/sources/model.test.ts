import { describe, expect, it } from 'vitest'
import {
	createBody,
	draftOf,
	EMPTY_DRAFT,
	eventTime,
	filterSources,
	latestEvents,
	slugFromName,
	sourcesOfAgent,
	sourcesWithLatestEvents,
	updateBody,
	validateDraft,
} from '#/domain/sources/model'
import { source, sourceEvent } from '#/domain/sources/test-fixtures'

const draft = (extra = {}) => ({
	...EMPTY_DRAFT,
	name: 'Pièces Chatwoot',
	slug: 'pieces-chatwoot',
	...extra,
})

describe('sources model', () => {
	it('derives a kebab-case slug from the name', () => {
		expect(slugFromName('Pièces reçues sur Chatwoot !')).toBe(
			'pieces-recues-sur-chatwoot',
		)
		expect(slugFromName(`${'a'.repeat(59)} b`)).toBe('a'.repeat(59))
	})

	it('validates name, slug and auto-run agent', () => {
		expect(validateDraft(draft())).toBeNull()
		expect(validateDraft(draft({ name: ' ' }))).toMatch(/nom/)
		expect(validateDraft(draft({ slug: 'Pas Kebab' }))).toMatch(/kebab/)
		expect(validateDraft(draft({ autoRun: true }))).toMatch(/agent/)
		expect(
			validateDraft(draft({ autoRun: true, defaultAgentId: 'a-dev' })),
		).toBeNull()
	})

	it('builds a webhook creation body with null ids', () => {
		expect(createBody(draft({ allowWrites: true }))).toEqual({
			kind: 'webhook',
			name: 'Pièces Chatwoot',
			slug: 'pieces-chatwoot',
			description: '',
			enabled: true,
			default_agent_id: null,
			project_id: null,
			auto_run: false,
			allow_writes: false,
		})
	})

	it('patches only the changed fields and clears ids with null', () => {
		const current = source('s1', {
			name: 'Pièces Chatwoot',
			slug: 'pieces-chatwoot',
			default_agent_id: 'a-dev',
			project_id: 'p1',
		})
		expect(updateBody(current, draftOf(current))).toEqual({})
		expect(
			updateBody(current, {
				...draftOf(current),
				defaultAgentId: '',
				projectId: '',
				description: 'x',
			}),
		).toEqual({ default_agent_id: null, project_id: null, description: 'x' })
	})

	it('filters by text and by default agent', () => {
		const items = [
			source('a', { name: 'Chatwoot', default_agent_id: 'a-dev' }),
			source('b', { name: 'GitLab', description: 'merge requests' }),
		]
		expect(filterSources(items, 'merge').map((s) => s.id)).toEqual(['b'])
		expect(filterSources(items, ' ').map((s) => s.id)).toEqual(['a', 'b'])
		expect(sourcesOfAgent(items, 'a-dev').map((s) => s.id)).toEqual(['a'])
	})
})

describe('latest events', () => {
	it('keeps only the sources that can hold the most recent events', () => {
		const items = [
			source('quiet'),
			source('old', { last_event_at: '2026-11-01T00:00:00Z' }),
			source('new', { last_event_at: '2026-11-03T00:00:00Z' }),
			source('mid', { last_event_at: '2026-11-02T00:00:00Z' }),
		]
		expect(sourcesWithLatestEvents(items, 2).map((s) => s.id)).toEqual([
			'new',
			'mid',
		])
	})

	it('merges the lists newest first and cuts them', () => {
		const a = [
			sourceEvent('a1', { received_at: '2026-11-18T10:00:00Z' }),
			sourceEvent('a2', { received_at: '2026-11-18T08:00:00Z' }),
		]
		const b = [sourceEvent('b1', { received_at: '2026-11-18T09:00:00Z' })]
		expect(latestEvents([a, b], 2).map((e) => e.id)).toEqual(['a1', 'b1'])
	})

	it('formats the time like the studio list', () => {
		const now = new Date(2026, 11, 20, 12, 0)
		expect(eventTime(new Date(2026, 11, 20, 4, 12).toISOString(), now)).toBe(
			'04:12',
		)
		expect(eventTime(new Date(2026, 11, 19, 23, 0).toISOString(), now)).toBe(
			'hier',
		)
		expect(eventTime(new Date(2026, 11, 2, 9, 0).toISOString(), now)).toBe(
			'2 déc.',
		)
		expect(eventTime('nope', now)).toBe('')
	})
})
