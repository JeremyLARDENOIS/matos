import { describe, expect, it } from 'vitest'
import type { Schemas } from '#/api/api.client'
import {
	EMPTY_DRAFT,
	isRunActive,
	proposedOf,
	submitBody,
	validateDraft,
} from '#/domain/transcripts/model'
import { plainLines, turnLines } from '#/domain/transcripts/transcript-lines'

const project = {
	id: 'p1',
	name: 'Site',
	client: { id: 'c1', name: 'Acme' },
} as Schemas.ProjectResponse

const card = (id: string, column: string, transcript: string | null) =>
	({
		id,
		column,
		provenance: transcript
			? { transcript_id: transcript, start: 0, end: 1, quote: '' }
			: null,
	}) as Schemas.CardResponse

describe('submitBody', () => {
	it('sends only the title and body when nothing else is set', () => {
		expect(
			submitBody(
				{
					...EMPTY_DRAFT,
					title: ' Point ',
					lines: plainLines('Alice : salut'),
				},
				[],
			),
		).toEqual({ title: 'Point', body: 'Alice : salut' })
	})

	it('adds the optional fields and the client of the project', () => {
		expect(
			submitBody(
				{
					title: 'Point',
					lines: turnLines([{ speaker: 's0', text: 'salut' }]),
					meetingDate: '2026-12-01',
					participants: [
						{
							id: 'voice-s0',
							voice: 's0',
							label: 'Intervenant 1',
							name: 'Alice',
							role: 'CPO',
						},
					],
					projectId: 'p1',
				},
				[project],
			),
		).toEqual({
			title: 'Point',
			body: 'Alice : salut',
			meeting_date: '2026-12-01',
			participants: [{ name: 'Alice', role: 'CPO' }],
			project_id: 'p1',
			client_id: 'c1',
		})
	})
})

describe('validateDraft', () => {
	it('requires a title then a body', () => {
		expect(validateDraft(EMPTY_DRAFT)).toBe('Le titre est obligatoire.')
		expect(validateDraft({ ...EMPTY_DRAFT, title: 'a' })).toBe(
			'Le transcript est obligatoire.',
		)
		expect(
			validateDraft({ ...EMPTY_DRAFT, title: 'a', lines: plainLines('b') }),
		).toBe(undefined)
	})
})

describe('proposedOf', () => {
	it('keeps the proposed cards of the transcript', () => {
		const cards = [
			card('a', 'proposed', 't1'),
			card('b', 'proposed', 't2'),
			card('c', 'todo', 't1'),
			card('d', 'proposed', null),
		]
		expect(proposedOf(cards, 't1').map((entry) => entry.id)).toEqual(['a'])
	})
})

describe('isRunActive', () => {
	it('polls while queued or running only', () => {
		expect(isRunActive('queued')).toBe(true)
		expect(isRunActive('running')).toBe(true)
		expect(isRunActive('succeeded')).toBe(false)
		expect(isRunActive('paused')).toBe(true)
		expect(isRunActive('failed')).toBe(false)
		expect(isRunActive('cancelled')).toBe(false)
	})
})
