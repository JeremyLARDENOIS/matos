import { describe, expect, it } from 'vitest'
import {
	defaultGithubDraft,
	githubDraftOf,
	githubDto,
	githubError,
	githubText,
	githubWebhookUrl,
	repositoriesText,
	subjectUrl,
	toggleRepository,
} from '#/domain/routines/github'

describe('github trigger draft', () => {
	it('sends a pull request trigger with its filters', () => {
		expect(
			githubDto({
				...defaultGithubDraft(),
				label: ' review ',
				baseBranch: ' main ',
				repositories: ['acme/api'],
			}),
		).toEqual({
			event: 'pull_request_opened',
			label: 'review',
			command: null,
			repositories: ['acme/api'],
			base_branch: 'main',
			skip_drafts: true,
			reply: true,
		})
	})

	it('drops the filters an event does not take', () => {
		expect(
			githubDto({
				...defaultGithubDraft(),
				event: 'issue_opened',
				baseBranch: 'main',
				skipDrafts: false,
			}),
		).toMatchObject({ base_branch: null, skip_drafts: true, command: null })
		expect(
			githubDto({ ...defaultGithubDraft(), event: 'mention', label: 'x' }),
		).toMatchObject({ label: null, command: '/matos' })
	})

	it('requires a label for a labeled trigger', () => {
		expect(githubError({ ...defaultGithubDraft(), event: 'labeled' })).toMatch(
			/label/,
		)
		expect(
			githubError({ ...defaultGithubDraft(), event: 'labeled', label: 'bug' }),
		).toBeNull()
	})

	it('refuses a command without a slash or with a space', () => {
		const mention = { ...defaultGithubDraft(), event: 'mention' as const }
		expect(githubError({ ...mention, command: 'matos' })).toMatch(/commence/)
		expect(githubError({ ...mention, command: '/ma tos' })).toMatch(/espace/)
		expect(githubError({ ...mention, command: '/review' })).toBeNull()
	})

	it('reads back a saved trigger', () => {
		expect(
			githubDraftOf({
				event: 'labeled',
				label: 'matos',
				repositories: ['acme/api'],
				reply: false,
			}),
		).toEqual({
			...defaultGithubDraft(),
			event: 'labeled',
			label: 'matos',
			repositories: ['acme/api'],
			reply: false,
		})
	})
})

describe('github trigger text', () => {
	it('summarizes the event', () => {
		expect(githubText({ event: 'pull_request_opened' })).toBe(
			'PR ouverte ou prête pour review',
		)
		expect(githubText({ event: 'issue_opened', label: 'bug' })).toBe(
			'Issue créée · « bug »',
		)
		expect(githubText({ event: 'labeled', label: 'matos' })).toBe(
			'Label « matos »',
		)
		expect(githubText({ event: 'mention', command: '/review' })).toBe(
			'Commande /review',
		)
		expect(repositoriesText({ event: 'issue_opened' })).toMatch(/Tous/)
	})

	it('toggles a repository without minding the case', () => {
		expect(toggleRepository(['Acme/Api'], 'acme/api')).toEqual([])
		expect(toggleRepository([], 'acme/api')).toEqual(['acme/api'])
	})

	it('links a subject to GitHub', () => {
		expect(subjectUrl('acme/api#12')).toBe(
			'https://github.com/acme/api/issues/12',
		)
		expect(subjectUrl('pas un sujet')).toBeNull()
	})

	it('builds the webhook URL from the API or the console origin', () => {
		expect(githubWebhookUrl('https://api.test/', 'https://app.test')).toBe(
			'https://api.test/api/v1/github/webhook',
		)
		expect(githubWebhookUrl('', 'https://app.test')).toBe(
			'https://app.test/api/v1/github/webhook',
		)
	})
})
