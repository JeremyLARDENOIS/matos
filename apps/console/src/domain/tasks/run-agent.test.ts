import { describe, expect, it } from 'vitest'
import {
	cardPullRequest,
	pullRequestLink,
	pullRequestLinks,
} from '#/domain/tasks/pull-request'
import {
	canRunAgent,
	describeRunError,
	extraCandidates,
	initialRunPlan,
	mentionedRepository,
	runIconStatus,
	runRequest,
	toggleExtra,
	writesHint,
} from '#/domain/tasks/run-agent'
import { ApiRequestError } from '#/lib/api-error'

const GRANTS = ['acme/web', 'acme/web-admin']

describe('mentionedRepository', () => {
	it('finds the granted repository the task names, whole name only', () => {
		expect(
			mentionedRepository(GRANTS, 'Audite le dépôt ACME/Web-Admin stp'),
		).toBe('acme/web-admin')
		expect(mentionedRepository(GRANTS, 'Audite le dépôt acme/web.')).toBe(
			'acme/web',
		)
		expect(mentionedRepository(GRANTS, 'Audite acme/website')).toBeUndefined()
		expect(mentionedRepository(GRANTS, 'Rien à voir')).toBeUndefined()
	})
})

describe('initialRunPlan', () => {
	it('picks the repository the task names', () => {
		expect(initialRunPlan(GRANTS, true, 'Audite acme/web-admin')).toEqual({
			target: 'repository',
			repository: 'acme/web-admin',
			baseBranch: '',
			allowWrites: false,
			extraRepositories: ['acme/web'],
		})
	})

	it('keeps connectors when the agent has some and the task names no repository', () => {
		expect(initialRunPlan(GRANTS, true, 'Relance les clients')).toMatchObject({
			target: 'connectors',
			repository: 'acme/web',
		})
	})

	it('works on a repository when the agent has no connector', () => {
		expect(initialRunPlan(GRANTS, false, '')).toMatchObject({
			target: 'repository',
			repository: 'acme/web',
		})
		expect(initialRunPlan([], false, '').target).toBe('connectors')
	})

	it('takes every granted repository a run can hold', () => {
		const grants = ['o/a', 'o/b', 'o/c', 'o/d', 'o/e']
		expect(initialRunPlan(grants, false, '').extraRepositories).toEqual(
			grants.slice(1),
		)
		expect(
			initialRunPlan([...grants, 'o/f'], false, '').extraRepositories,
		).toEqual([])
	})
})

describe('runRequest', () => {
	const plan = initialRunPlan(['acme/web'], false, '')

	it('sends the repository and a trimmed base branch only when set', () => {
		expect(runRequest(plan, 3)).toEqual({
			expected_version: 3,
			allow_writes: false,
			repository: 'acme/web',
		})
		expect(
			runRequest({ ...plan, baseBranch: ' develop ', allowWrites: true }, 3),
		).toEqual({
			expected_version: 3,
			allow_writes: true,
			repository: 'acme/web',
			base_branch: 'develop',
		})
	})

	it('omits the repository for a connectors run', () => {
		expect(runRequest({ ...plan, target: 'connectors' }, 4)).toEqual({
			expected_version: 4,
			allow_writes: false,
		})
	})
})

describe('writesHint', () => {
	it('explains what writes mean for each target', () => {
		const plan = initialRunPlan(GRANTS, false, '')
		expect(writesHint(plan)).toBe(
			"Audit en lecture seule : l'agent lit le code et produit un rapport.",
		)
		expect(writesHint({ ...plan, allowWrites: true })).toBe(
			"L'agent pousse une branche et ouvre une PR brouillon.",
		)
		expect(writesHint({ ...plan, target: 'connectors' })).toMatch(
			/service connecté/,
		)
	})
})

describe('canRunAgent', () => {
	it('needs an assignee and an open card, not a connector', () => {
		expect(canRunAgent('todo', true)).toBe(true)
		expect(canRunAgent('todo', false)).toBe(false)
		expect(canRunAgent('done', true)).toBe(false)
		expect(canRunAgent('rejected', true)).toBe(false)
	})
})

describe('describeRunError', () => {
	const error = (status: number, code: string, message = code) =>
		new ApiRequestError(status, code, message)

	it.each([
		[
			error(422, 'repository_not_granted'),
			'agent_repositories',
			/n'a pas accès à ce dépôt/,
		],
		[
			error(422, 'invalid', 'base_branch is not a valid branch name'),
			'message',
			/branche de base est invalide/,
		],
		[error(409, 'github_not_connected'), 'github', /GitHub n'est pas connecté/],
		[
			error(
				409,
				'provider_not_usable',
				"Le fournisseur « Équipe » de l'agent est désactivé.",
			),
			'message',
			/« Équipe » de l'agent est désactivé/,
		],
		[
			error(409, 'conflict', 'github_not_connected'),
			'github',
			/GitHub n'est pas connecté/,
		],
		[
			error(403, 'forbidden', 'repository_not_allowed'),
			'github',
			/ajoute-le à l'installation/,
		],
		[
			error(409, 'conflict', 'execution_already_active'),
			'message',
			/déjà en cours/,
		],
		[
			error(409, 'no_provider', 'no LLM provider is connected'),
			'no_provider',
			/Aucun fournisseur LLM connecté/,
		],
		[
			error(409, 'agent_identity_not_active'),
			'message',
			/identité FerrisKey de l'agent n'est pas encore prête/,
		],
		[error(409, 'budget_spent'), 'message', /budget mensuel/],
		[error(422, 'agent_paused'), 'message', /en pause/],
		[error(422, 'agent_archived'), 'message', /archivé/],
		[error(422, 'agent_read_only'), 'message', /lecture seule/],
		[
			error(409, 'not_connected', 'connector mestier is not connected'),
			'not_connected',
			/Un connecteur de l'agent n'est pas connecté/,
		],
		[
			error(422, 'agent_without_connector'),
			'agent_repositories',
			/ses dépôts GitHub/,
		],
	])('maps %o', (input, kind, message) => {
		const info = describeRunError(input)
		expect(info.kind).toBe(kind)
		expect(info.message).toMatch(message)
		expect(info.stale).toBe(false)
	})

	it('shows why the executor is disabled', () => {
		const info = describeRunError(
			error(
				409,
				'executor_disabled',
				'repository runs are disabled: EXECUTOR_NAMESPACE is not set',
			),
		)
		expect(info.message).toBe(
			'Les exécutions sur un dépôt sont désactivées sur ce serveur : EXECUTOR_NAMESPACE is not set.',
		)
	})

	it('marks a version conflict as stale', () => {
		expect(describeRunError(error(409, 'conflict', 'version')).stale).toBe(true)
	})
})

describe('pullRequestLink', () => {
	it('extracts the first GitHub pull request of a comment', () => {
		expect(
			pullRequestLink(
				'Claude Code a ouvert une pull request en brouillon : https://github.com/acme/web/pull/12\n\nRésumé',
			),
		).toEqual({
			url: 'https://github.com/acme/web/pull/12',
			repository: 'acme/web',
			number: 12,
		})
		expect(pullRequestLink('Aucun changement.')).toBeNull()
	})
})

describe('pullRequestLinks', () => {
	it('lists every distinct pull request in order', () => {
		const links = pullRequestLinks(
			'https://github.com/acme/web/pull/12 puis https://github.com/acme/api/pull/3 et encore https://github.com/acme/web/pull/12',
		)
		expect(links.map((l) => `${l.repository}#${l.number}`)).toEqual([
			'acme/web#12',
			'acme/api#3',
		])
		expect(pullRequestLinks('rien')).toEqual([])
	})
})

describe('extra repositories', () => {
	const plan = {
		target: 'repository' as const,
		repository: 'acme/web',
		baseBranch: '',
		allowWrites: true,
		extraRepositories: [] as string[],
	}

	it('sends extra_repositories only when non-empty', () => {
		expect(runRequest(plan, 2)).not.toHaveProperty('extra_repositories')
		expect(
			runRequest({ ...plan, extraRepositories: ['acme/api'] }, 2),
		).toMatchObject({ extra_repositories: ['acme/api'] })
	})

	it('drops the primary from the extras', () => {
		expect(
			runRequest({ ...plan, extraRepositories: ['acme/web'] }, 2),
		).not.toHaveProperty('extra_repositories')
		expect(extraCandidates(['acme/web', 'acme/api'], 'acme/web')).toEqual([
			'acme/api',
		])
	})

	it('caps the extras at four', () => {
		const four = ['a/1', 'a/2', 'a/3', 'a/4']
		expect(toggleExtra(four, 'a/5', true)).toEqual(four)
		expect(toggleExtra(four, 'a/4', false)).toEqual(['a/1', 'a/2', 'a/3'])
	})

	it('explains too_many_repositories', () => {
		expect(
			describeRunError(new ApiRequestError(422, 'too_many_repositories', 'x'))
				.message,
		).toBe('Trop de dépôts : 4 dépôts supplémentaires au plus, sans doublon.')
	})
})

describe('runIconStatus', () => {
	it('follows the latest run, unless the card is already closed', () => {
		expect(runIconStatus('todo', undefined)).toBe('todo')
		expect(runIconStatus('todo', { status: 'running' })).toBe('progress')
		expect(runIconStatus('todo', { status: 'queued' })).toBe('queued')
		expect(runIconStatus('done', { status: 'succeeded' })).toBe('done')
		expect(runIconStatus('progress', { status: 'succeeded' })).toBe('progress')
		expect(runIconStatus('todo', { status: 'succeeded' })).toBe('todo')
		expect(runIconStatus('todo', { status: 'failed' })).toBe('failed')
		expect(runIconStatus('todo', { status: 'cancelled' })).toBe('stopped')
		expect(runIconStatus('done', { status: 'failed' })).toBe('done')
		expect(runIconStatus('cancelled', { status: 'succeeded' })).toBe(
			'cancelled',
		)
	})
})

describe('describeRunError autonomy', () => {
	it('explains a refused write run for an ask or read_only agent', () => {
		const info = describeRunError(new ApiRequestError(403, 'forbidden', 'x'), {
			allowWrites: true,
		})
		expect(info.message).toMatch(/autonomie/)
		expect(info.message).toMatch(/Sur validation/)
	})

	it('keeps the generic message for a read run', () => {
		expect(
			describeRunError(new ApiRequestError(403, 'forbidden', 'x')).message,
		).toBe("Tu n'as pas le droit d'exécuter cet agent.")
	})
})

describe('cardPullRequest', () => {
	it('is the last pull request an agent or Matos cited, not a member', () => {
		expect(
			cardPullRequest([
				{
					author_actor: 'agent:dev',
					body: 'PR https://github.com/acme/web/pull/3',
				},
				{
					author_actor: 'agent:dev',
					body: 'PR https://github.com/acme/web/pull/4',
				},
				{
					author_actor: null,
					body: 'vu https://github.com/acme/web/pull/9',
				},
			])?.number,
		).toBe(4)
		expect(cardPullRequest([{ author_actor: null, body: 'rien' }])).toBeNull()
	})
})
