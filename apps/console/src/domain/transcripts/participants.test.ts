import { describe, expect, it } from 'vitest'
import {
	detectedSlots,
	emptySlot,
	namedSlots,
	PARTICIPANT_MAX_LENGTH,
	PARTICIPANTS_MAX,
	type ParticipantSlot,
	participantsOf,
	validateSlots,
	voiceLabel,
} from '#/domain/transcripts/participants'
import { turnLines } from '#/domain/transcripts/transcript-lines'

const LINES = turnLines([
	{ speaker: 's0', text: 'Bonjour.' },
	{ speaker: 's1', text: 'Salut.' },
	{ speaker: 's0', text: 'Oui.' },
])

const manual = (name: string, role = ''): ParticipantSlot => ({
	...emptySlot([]),
	name,
	role,
})

describe('slots', () => {
	it('gives one empty slot per detected voice', () => {
		expect(
			detectedSlots(LINES).map(({ label, name, role }) => [label, name, role]),
		).toEqual([
			['Intervenant 1', '', ''],
			['Intervenant 2', '', ''],
		])
	})

	it('fills the name when the file already gives it', () => {
		const lines = turnLines([{ speaker: 'Alice', text: 'Oui.' }])
		expect(namedSlots(lines)[0]).toMatchObject({
			label: 'Alice',
			name: 'Alice',
		})
	})

	it('gives a new id to each added participant', () => {
		const first = emptySlot([])
		const second = emptySlot([first])
		expect(emptySlot([second]).id).not.toBe(second.id)
		expect(second.id).not.toBe(first.id)
	})
})

describe('voiceLabel', () => {
	it('uses the typed name, then the default label', () => {
		const slots = detectedSlots(LINES).map((slot, index) =>
			index === 0 ? { ...slot, name: ' Alice ' } : slot,
		)
		const labelOf = voiceLabel(slots)
		expect([labelOf('s0'), labelOf('s1')]).toEqual(['Alice', 'Intervenant 2'])
	})
})

describe('participantsOf', () => {
	it('sends the name and the role, without the empty slots', () => {
		expect(
			participantsOf([
				...detectedSlots(LINES),
				manual(' Alice  Martin ', ' CPO, Acme '),
				manual('Dupont, Jean'),
			]),
		).toEqual([
			{ name: 'Alice Martin', role: 'CPO, Acme' },
			{ name: 'Dupont Jean' },
		])
	})

	it('names a voice by its label when only the role is known', () => {
		const [slot] = detectedSlots(LINES)
		expect(
			participantsOf([{ ...(slot as ParticipantSlot), role: 'Client' }]),
		).toEqual([{ name: 'Intervenant 1', role: 'Client' }])
	})

	it('merges two voices of the same person and keeps the known role', () => {
		expect(participantsOf([manual('Alice'), manual('alice', 'CTO')])).toEqual([
			{ name: 'Alice', role: 'CTO' },
		])
	})
})

describe('validateSlots', () => {
	it('accepts empty slots and the limits, counted in characters', () => {
		const longest = '😀'.repeat(PARTICIPANT_MAX_LENGTH)
		expect(
			validateSlots([...detectedSlots(LINES), manual(longest, longest)]),
		).toBe(undefined)
	})

	it('refuses a role without a name, long texts and too many people', () => {
		expect(validateSlots([manual('', 'CTO')])).toMatch(/Donne un nom/)
		const long = 'x'.repeat(PARTICIPANT_MAX_LENGTH + 1)
		expect(validateSlots([manual(long)])).toMatch(/Un nom .* 100 caractères/)
		expect(validateSlots([manual('A', long)])).toMatch(
			/Un rôle .* 100 caractères/,
		)
		const crowd = Array.from({ length: PARTICIPANTS_MAX + 1 }, (_, index) =>
			manual(`P${index}`),
		)
		expect(validateSlots(crowd)).toMatch(/50 participants/)
	})
})
