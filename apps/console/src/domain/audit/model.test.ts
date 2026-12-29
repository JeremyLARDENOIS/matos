import { describe, expect, it } from 'vitest'
import type { Schemas } from '#/api/api.client'
import {
	describeBudgetError,
	draftsOf,
	eventActsFor,
	eventCost,
	eventDecision,
	eventReason,
	eventResource,
	eventWhen,
	groupByDay,
	initials,
	monthWindow,
	overrideRequestOf,
	runAgent,
	runDuration,
	saveRequestOf,
	subjectOf,
} from '#/domain/audit/model'

const run = (
	extra: Partial<Schemas.RunResponse> = {},
): Schemas.RunResponse => ({
	id: 'r1',
	status: 'succeeded',
	initiated_by: 'u',
	pipeline: [],
	created_at: '2026-11-18T10:00:00Z',
	...extra,
})

describe('runAgent', () => {
	it('reads the agent reference of a run', () => {
		const agent = {
			id: 'a1',
			name: 'Iris',
		} as unknown as Schemas.RunResponse['agent']
		expect(runAgent(run({ agent }))).toEqual({ id: 'a1', name: 'Iris' })
		expect(runAgent(run({ agent: null }))).toBeNull()
		expect(runAgent(run())).toBeNull()
	})
})

describe('runDuration', () => {
	it('formats seconds, minutes and hours', () => {
		const start = '2026-11-18T10:00:00Z'
		expect(
			runDuration(
				run({ started_at: start, finished_at: '2026-11-18T10:00:14Z' }),
			),
		).toBe('14 s')
		expect(
			runDuration(
				run({ started_at: start, finished_at: '2026-11-18T10:01:42Z' }),
			),
		).toBe('1 min 42')
		expect(
			runDuration(
				run({ started_at: start, finished_at: '2026-11-18T13:05:00Z' }),
			),
		).toBe('3 h 05')
		expect(runDuration(run())).toBe('–')
	})

	it('measures a running run against now', () => {
		const now = Date.parse('2026-11-18T10:00:30Z')
		expect(runDuration(run({ started_at: '2026-11-18T10:00:00Z' }), now)).toBe(
			'30 s',
		)
	})
})

describe('monthWindow', () => {
	it('spans the current UTC month', () => {
		expect(monthWindow(new Date('2026-12-18T10:00:00Z'))).toEqual({
			from: '2026-12-01T00:00:00.000Z',
			to: '2027-01-01T00:00:00.000Z',
		})
	})
})

describe('initials', () => {
	it('takes the first and last word', () => {
		expect(initials('Baptiste Parmantier')).toBe('BP')
		expect(initials('François-Guillaume de Ribreau')).toBe('FR')
		expect(initials('admin')).toBe('AD')
	})
})

describe('groupByDay', () => {
	it('keeps the order and groups consecutive days', () => {
		const event = (id: string, occurred_at: string) =>
			({ id, occurred_at }) as Schemas.AuditEventResponse
		const groups = groupByDay([
			event('1', '2026-11-18T12:00:00'),
			event('2', '2026-11-18T09:00:00'),
			event('3', '2026-11-17T09:00:00'),
		])
		expect(groups.map((g) => g.events.map((e) => e.id))).toEqual([
			['1', '2'],
			['3'],
		])
	})
})

describe('budgets', () => {
	const budgets: Schemas.BudgetResponse[] = [
		{
			id: 'b-org',
			override_cents: 0,
			scope: 'organization',
			monthly_limit_cents: 40_000,
			alert_threshold_percent: 80,
			spent_micros: 0,
			percent: 0,
			alert: false,
			exceeded: false,
			updated_by: 'x',
			updated_at: 'x',
		},
		{
			id: 'b-a1',
			override_cents: 0,
			scope: 'agent',
			agent_id: 'a1',
			agent_name: 'Iris',
			monthly_limit_cents: 1_050,
			alert_threshold_percent: 90,
			spent_micros: 0,
			percent: 0,
			alert: false,
			exceeded: false,
			updated_by: 'x',
			updated_at: 'x',
		},
	]

	it('round-trips the drafts into a full replacement request', () => {
		const drafts = draftsOf(budgets)
		expect(drafts[1]).toEqual({
			agentId: 'a1',
			label: 'Iris',
			limit: '10.5',
			threshold: '90',
		})
		expect(saveRequestOf(drafts)).toEqual({
			ok: true,
			request: {
				organization: {
					monthly_limit_cents: 40_000,
					alert_threshold_percent: 80,
				},
				agents: [
					{
						agent_id: 'a1',
						monthly_limit_cents: 1_050,
						alert_threshold_percent: 90,
					},
				],
				members: [],
			},
		})
	})

	it('shows limits in the organization currency and converts entries back to USD cents', () => {
		const eur = { currency: 'EUR', rate: 0.9 }
		const drafts = draftsOf(budgets, eur)
		expect(drafts[0]?.limit).toBe('360')
		expect(
			saveRequestOf(
				[{ agentId: null, label: 'Organisation', limit: '90', threshold: '' }],
				eur,
			),
		).toEqual({
			ok: true,
			request: {
				organization: { monthly_limit_cents: 10_000 },
				agents: [],
				members: [],
			},
		})
		expect(overrideRequestOf('90', 'Pic', eur)).toEqual({
			ok: true,
			request: { extra_cents: 10_000, reason: 'Pic' },
		})
	})

	it('carries a member budget through the drafts and into the request', () => {
		const member: Schemas.BudgetResponse = {
			id: 'b-alice',
			override_cents: 0,
			scope: 'member',
			member_subject: 'user-alice',
			member_name: 'Alice Martin',
			monthly_limit_cents: 2_000,
			alert_threshold_percent: 70,
			spent_micros: 0,
			percent: 0,
			alert: false,
			exceeded: false,
			updated_by: 'x',
			updated_at: 'x',
		}
		const drafts = draftsOf([member])
		expect(drafts).toEqual([
			{
				agentId: null,
				memberSubject: 'user-alice',
				label: 'Alice Martin (membre)',
				limit: '20',
				threshold: '70',
			},
		])
		expect(saveRequestOf(drafts)).toEqual({
			ok: true,
			request: {
				organization: null,
				agents: [],
				members: [
					{
						member_subject: 'user-alice',
						monthly_limit_cents: 2_000,
						alert_threshold_percent: 70,
					},
				],
			},
		})
	})

	it('sends a null organization when its budget is removed', () => {
		const result = saveRequestOf(draftsOf(budgets).slice(1))
		expect(result.ok && result.request.organization).toBeNull()
	})

	it('accepts a comma and omits an empty threshold', () => {
		const result = saveRequestOf([
			{ agentId: null, label: 'Organisation', limit: '12,5', threshold: '' },
		])
		expect(result).toEqual({
			ok: true,
			request: {
				organization: { monthly_limit_cents: 1_250 },
				agents: [],
				members: [],
			},
		})
	})

	it('rejects invalid amounts and thresholds', () => {
		expect(
			saveRequestOf([
				{ agentId: null, label: 'Organisation', limit: 'abc', threshold: '80' },
			]),
		).toEqual({
			ok: false,
			reason: 'Montant invalide pour Organisation.',
		})
		expect(
			saveRequestOf([
				{ agentId: 'a1', label: 'Iris', limit: '10', threshold: '150' },
			]).ok,
		).toBe(false)
	})

	it('explains a forbidden save', () => {
		expect(describeBudgetError({ status: 403 })).toContain('administrateurs')
		expect(describeBudgetError(new Error('x'))).toBe(
			"Les budgets n'ont pas pu être enregistrés.",
		)
	})
})

const auditEvent = (
	extra: Partial<Schemas.AuditEventResponse> = {},
): Schemas.AuditEventResponse => ({
	id: 'e1',
	topic: 'runs',
	type: 'run.step_finished',
	occurred_at: '2026-12-20T09:00:00Z',
	actor: { kind: 'agent', id: 'a1', name: 'Dev' },
	summary: 'a terminé une étape',
	severity: 'info',
	payload: {},
	...extra,
})

describe('audit event facts', () => {
	it('reads the human decision of approval events only', () => {
		expect(eventDecision(auditEvent({ type: 'approval.requested' }))).toEqual({
			label: 'Humain requis',
			tone: 'warn',
		})
		expect(
			eventDecision(
				auditEvent({
					type: 'approval.decided',
					payload: { status: 'rejected' },
				}),
			),
		).toEqual({ label: 'Refusé', tone: 'crit' })
		expect(eventDecision(auditEvent())).toBeNull()
	})

	it('reads the cost, the resource, the reason and who the agent acts for', () => {
		const step = auditEvent({
			payload: { cost_micros: 80_000, initiated_by: 'nathael' },
			card_id: 'c0ffee00-0000-4000-8000-000000000001',
		})
		expect(eventCost(step)).toBe(80_000)
		expect(eventCost(auditEvent())).toBeNull()
		expect(eventResource(step)).toBe('tâche c0ffee00')
		expect(eventResource(auditEvent({ payload: { tool: 'gmail.send' } }))).toBe(
			'gmail.send',
		)
		expect(eventResource(auditEvent())).toBeNull()
		expect(eventActsFor(step)).toBe('nathael')
		expect(eventReason(auditEvent({ payload: { failure: 'timeout' } }))).toBe(
			'timeout',
		)
	})

	it('names the subject by its kind', () => {
		expect(subjectOf({ kind: 'agent', id: 'a1', name: 'Dev' })).toBe('agent:a1')
		expect(subjectOf({ kind: 'member', id: 'u1', name: 'Camille' })).toBe(
			'user:u1',
		)
		expect(subjectOf({ kind: 'system', name: 'Matos' })).toBe('system')
	})
})

describe('eventWhen', () => {
	const now = new Date(2026, 11, 20, 12, 0)

	it('gives the time today, « hier » the day before, then the date', () => {
		expect(eventWhen(new Date(2026, 11, 20, 4, 14).toISOString(), now)).toBe(
			'04:14',
		)
		expect(eventWhen(new Date(2026, 11, 19, 23, 0).toISOString(), now)).toBe(
			'hier',
		)
		expect(eventWhen(new Date(2026, 11, 16, 9, 0).toISOString(), now)).toMatch(
			/^16 déc/,
		)
	})
})
