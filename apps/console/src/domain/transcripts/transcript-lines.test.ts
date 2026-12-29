import { describe, expect, it } from 'vitest'
import {
	editLines,
	plainLines,
	renderLines,
	sampleOf,
	turnLines,
	voicesOf,
} from '#/domain/transcripts/transcript-lines'

const TURNS = turnLines([
	{ speaker: 's0', text: ' Bonjour\nà tous. ' },
	{ speaker: 's1', text: 'Bonjour.' },
	{ speaker: 's0', text: 'On commence.' },
])
const NAMES: Record<string, string> = { s0: 'Alice', s1: 'Bob' }
const named = (voice: string) => NAMES[voice] ?? voice
const same = () => 'Alice'

describe('renderLines', () => {
	it('starts each turn with its voice and leaves plain text alone', () => {
		expect(renderLines(TURNS, named)).toBe(
			'Alice : Bonjour à tous.\nBob : Bonjour.\nAlice : On commence.',
		)
		expect(renderLines(plainLines('a\r\n\r\nb\n'), named)).toBe('a\n\nb\n')
	})
})

describe('voicesOf', () => {
	it('lists the voices in the order they speak', () => {
		expect(voicesOf(TURNS)).toEqual(['s0', 's1'])
		expect(voicesOf(plainLines('Alice : salut'))).toEqual([])
	})
})

describe('editLines', () => {
	const edit = (from: string, to: string, labelOf = named) =>
		editLines(TURNS, renderLines(TURNS, labelOf).replace(from, to), labelOf)

	it('keeps the voice of a line whose words change', () => {
		const lines = edit('Bob : Bonjour.', 'Bob : Bonsoir.')
		expect(lines[1]).toEqual({ voice: 's1', text: 'Bonsoir.' })
		expect([lines[0], lines[2]]).toEqual([TURNS[0], TURNS[2]])
	})

	it('keeps two voices apart even when they carry the same name', () => {
		const lines = edit('Bonjour.', 'Bonsoir.', same)
		expect(lines.map((line) => line.voice)).toEqual(['s0', 's1', 's0'])
	})

	it('recognises the voice of an added line and moves a corrected one', () => {
		expect(edit('Bob : Bonjour.', 'Bob : Bonjour.\nAlice : Oui.')[2]).toEqual({
			voice: 's0',
			text: 'Oui.',
		})
		expect(edit('Bob : Bonjour.', 'Alice : Bonjour.')[1]?.voice).toBe('s0')
	})

	it('turns a line without its label into plain text', () => {
		expect(edit('Bob : Bonjour.', 'Bonjour.')[1]).toEqual({
			voice: null,
			text: 'Bonjour.',
		})
	})

	it('forgets a deleted line and survives an emptied text', () => {
		expect(edit('Bob : Bonjour.\n', '')).toEqual([TURNS[0], TURNS[2]])
		expect(editLines(TURNS, '', named)).toEqual([{ voice: null, text: '' }])
	})
})

describe('sampleOf', () => {
	it('prefers the first sentence long enough to recognise someone', () => {
		const long = 'Je propose de livrer la première version vendredi.'
		const lines = turnLines([
			{ speaker: 's0', text: 'Oui.' },
			{ speaker: 's0', text: long },
			{ speaker: 's0', text: `${long} Et la seconde lundi.` },
		])
		expect(sampleOf(lines, 's0')).toEqual({ quote: long, turns: 3 })
	})

	it('falls back to the longest one', () => {
		expect(sampleOf(TURNS, 's0').quote).toBe('Bonjour à tous.')
		expect(sampleOf(TURNS, 's9')).toEqual({ quote: '', turns: 0 })
	})
})
