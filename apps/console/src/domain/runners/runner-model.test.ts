import { describe, expect, it } from 'vitest'
import {
	AUTOMATIC_RUNNER,
	activeSessionOf,
	cliLabel,
	integrationLabel,
	objectionLabel,
	type Runner,
	type RunnerSession,
	reviewGoing,
	reviewLabel,
	runnerOptions,
	sessionStatusLabel,
	signedInLabel,
} from '#/domain/runners/runner-model'

const runner = (id: string, online: boolean): Runner => ({
	id,
	name: `machine ${id}`,
	labels: [],
	harnesses: [],
	heartbeat_secs: 30,
	last_seen_at: '2026-12-05T10:00:00Z',
	online,
})

const session = (
	id: string,
	agentId: string,
	status: string,
): RunnerSession => ({
	id,
	card_id: 'card',
	agent_id: agentId,
	runner_id: 'poste',
	harness: 'claude',
	branch: `matos/${id}`,
	status,
	cli_session_id: null,
	created_at: '2026-12-05T10:00:00Z',
	last_turn_at: null,
	integration: { pending: false },
	review: { rounds: 0 },
})

describe('runner labels', () => {
	it('names the CLIs, their sign-in and the session statuses in French', () => {
		expect(cliLabel('claude')).toBe('Claude Code')
		expect(cliLabel('codex')).toBe('Codex')
		expect(cliLabel('vibe')).toBe('vibe')
		expect(signedInLabel(true)).toBe('connecté')
		expect(signedInLabel(false)).toBe('non connecté')
		expect(signedInLabel(null)).toBe('connexion inconnue')
		expect(sessionStatusLabel('active')).toBe('Active')
		expect(sessionStatusLabel('closed')).toBe('Close')
		expect(sessionStatusLabel('lost')).toBe('Perdue')
	})
})

describe('integrationLabel', () => {
	it('says where the last integration stands, and nothing before one', () => {
		expect(integrationLabel({ pending: false })).toBeUndefined()
		expect(integrationLabel({ pending: true, target_branch: 'main' })).toBe(
			'en cours dans main…',
		)
		expect(
			integrationLabel({
				pending: false,
				ok: true,
				mode: 'pull_request',
				target_branch: 'main',
			}),
		).toBe('pull request ouverte vers main')
		expect(
			integrationLabel({
				pending: false,
				ok: true,
				mode: 'direct',
				target_branch: 'main',
			}),
		).toBe('intégrée dans main')
		expect(
			integrationLabel({
				pending: false,
				ok: false,
				mode: 'direct',
				target_branch: 'main',
				reason: 'conflit',
			}),
		).toBe('échec dans main : conflit')
	})
})

describe('reviewLabel', () => {
	const objection = { file: 'src/a.rs', line: 3, text: 'pas de test' }
	const last = {
		run_id: 'r',
		harness: 'codex',
		reduced_independence: false,
		automatic: true,
		created_at: '2026-12-05T10:00:00Z',
		objections: [objection, { text: 'doc' }],
		criteria: [],
	}

	it('says where the review loop stands, and nothing while none runs', () => {
		expect(reviewLabel({ rounds: 0 })).toBeUndefined()
		expect(reviewLabel({ rounds: 0, state: 'reviewing' })).toBe('en relecture…')
		expect(reviewLabel({ rounds: 1, state: 'correcting' })).toBe(
			'correction en cours (tour 1)…',
		)
		expect(reviewLabel({ rounds: 0, state: 'approved' })).toBe('approuvée')
		expect(reviewLabel({ rounds: 0, state: 'changes_requested', last })).toBe(
			'objections (2)',
		)
		expect(reviewLabel({ rounds: 0, state: 'human_review' })).toBe(
			'attend une relecture humaine',
		)
		expect(
			reviewLabel({
				rounds: 2,
				state: 'waiting_decision',
				reason: 'objections encore présentes',
			}),
		).toBe('attend une décision : objections encore présentes')
		expect(reviewGoing({ rounds: 0, state: 'reviewing' })).toBe(true)
		expect(reviewGoing({ rounds: 1, state: 'correcting' })).toBe(true)
		expect(reviewGoing({ rounds: 0, state: 'approved' })).toBe(false)
	})

	it('places an objection in its file and line when it gives them', () => {
		expect(objectionLabel(objection)).toBe('src/a.rs:3 : pas de test')
		expect(objectionLabel({ file: 'README.md', text: 'typo' })).toBe(
			'README.md : typo',
		)
		expect(objectionLabel({ text: 'doc' })).toBe('doc')
	})
})

describe('activeSessionOf', () => {
	it("prefers the assignee's active session, else the newest active one", () => {
		const sessions = [
			session('s3', 'other', 'active'),
			session('s2', 'dev', 'active'),
			session('s1', 'dev', 'closed'),
		]
		expect(activeSessionOf(sessions, 'dev')?.id).toBe('s2')
		expect(activeSessionOf(sessions, 'nobody')?.id).toBe('s3')
		expect(activeSessionOf(sessions, null)?.id).toBe('s3')
		expect(activeSessionOf([session('s1', 'dev', 'closed')], 'dev')).toBe(
			undefined,
		)
	})
})

describe('runnerOptions', () => {
	it('starts with automatic and says which runners are online', () => {
		expect(
			runnerOptions([runner('poste', true), runner('vm2', false)], ''),
		).toEqual([
			{ value: '', label: AUTOMATIC_RUNNER },
			{ value: 'poste', label: 'machine poste (poste) · en ligne' },
			{ value: 'vm2', label: 'machine vm2 (vm2) · hors ligne' },
		])
	})

	it('keeps a pinned runner that never announced itself', () => {
		expect(runnerOptions([], 'absent')).toEqual([
			{ value: '', label: AUTOMATIC_RUNNER },
			{ value: 'absent', label: 'absent · jamais annoncé' },
		])
	})
})
