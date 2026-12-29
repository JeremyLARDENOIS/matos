import { describe, expect, it } from 'vitest'
import type { Schemas } from '#/api/api.client'
import {
	contextBanner,
	dependenciesLabel,
	hasTriageToShow,
	issueContextOf,
	launchBlockReason,
	NO_PROJECT_REASON,
	NO_REPOSITORY_REASON,
	repositoryOf,
	triageOf,
	triageRows,
} from '#/domain/tasks/issue-triage'

const entry = (
	rank: number,
	extra: Partial<Schemas.TriageEntryResponse> = {},
): Schemas.TriageEntryResponse => ({
	issue: rank + 10,
	title: `Issue ${rank}`,
	html_url: `https://github.test/o/r/issues/${rank + 10}`,
	rank,
	reason: 'Parce que',
	size: 'M',
	depends_on: [],
	questions: [],
	...extra,
})

const step = (
	execution: Schemas.ExecutionResponse | null,
): Schemas.StepResponse => ({
	cost_micros: 0,
	input_tokens: 0,
	output_tokens: 0,
	kind: 'execute',
	seq: 1,
	started_at: '2026-11-01T00:00:00Z',
	status: 'succeeded',
	tool_calls: [],
	execution,
})

describe('triageRows', () => {
	it('keeps the order received and gives rank 1 the plan only when proposed', () => {
		const rows = triageRows([entry(1), entry(2)], true)
		expect(rows.map((row) => row.action)).toEqual(['plan', 'launch'])
		expect(triageRows([entry(1)], false)[0]?.action).toBe('launch')
	})

	it('formats dependencies and omits them when empty', () => {
		expect(dependenciesLabel([7, 9])).toBe('Dépend de #7, #9')
		expect(dependenciesLabel([])).toBeNull()
	})
})

describe('hasTriageToShow', () => {
	it('needs an entry or a refusal', () => {
		expect(hasTriageToShow(null)).toBe(false)
		expect(hasTriageToShow({ entries: [], refused: [] })).toBe(false)
		expect(hasTriageToShow({ entries: [], refused: ['x'] })).toBe(true)
		expect(hasTriageToShow({ entries: [entry(1)], refused: [] })).toBe(true)
	})
})

describe('launchBlockReason', () => {
	it('explains why a launch is blocked', () => {
		expect(launchBlockReason(null, 'o/r')).toBe(NO_PROJECT_REASON)
		expect(launchBlockReason('p', null)).toBe(NO_REPOSITORY_REASON)
		expect(launchBlockReason('p', 'o/r')).toBeNull()
	})
})

describe('repositoryOf', () => {
	it('prefers the run repository, then the first of the card', () => {
		expect(repositoryOf({ repository: 'a/b' }, ['c/d'])).toBe('a/b')
		expect(repositoryOf({ repository: null }, ['c/d', 'e/f'])).toBe('c/d')
		expect(repositoryOf(undefined, [])).toBeNull()
	})
})

describe('timeline readers', () => {
	it('finds the triage and the issue context among the steps', () => {
		const triage = { entries: [entry(1)], refused: [] }
		const context = { status: 'unavailable', reason: 'unreachable' } as const
		const steps = [
			step(null),
			step({ triage, issue_context: context }),
			step({}),
		]
		expect(triageOf(steps)).toBe(triage)
		expect(issueContextOf(steps)).toBe(context)
		expect(triageOf([step(null)])).toBeNull()
	})
})

describe('contextBanner', () => {
	it('maps each unavailable reason and ignores an available context', () => {
		expect(
			contextBanner({ status: 'unavailable', reason: 'missing_permission' }),
		).toBe('missing_permission')
		expect(contextBanner({ status: 'unavailable', reason: 'boom' })).toBe(
			'unreachable',
		)
		expect(
			contextBanner({ status: 'available', issues: [], left_out: 0 }),
		).toBeNull()
		expect(contextBanner(null)).toBeNull()
	})
})
