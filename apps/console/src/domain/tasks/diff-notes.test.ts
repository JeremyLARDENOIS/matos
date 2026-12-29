import { describe, expect, it } from 'vitest'
import { parsePatch } from '#/domain/tasks/checkpoints'
import {
	anchorLabel,
	extendSelection,
	inSelection,
	notesEndingAt,
	numberPatch,
	sendLabel,
} from '#/domain/tasks/diff-notes'

const PATCH = [
	'diff --git a/src/a.ts b/src/a.ts',
	'--- a/src/a.ts',
	'+++ b/src/a.ts',
	'@@ -10,3 +10,4 @@ fn',
	' same',
	'-old',
	'+new',
	'+added',
	' tail',
	'diff --git a/gone.ts b/gone.ts',
	'--- a/gone.ts',
	'+++ /dev/null',
	'@@ -1 +0,0 @@',
	'-bye',
].join('\n')

describe('numberPatch', () => {
	it('gives each line its file, side and number', () => {
		const lines = numberPatch(parsePatch(PATCH))
		const target = lines.map((line) => line.target)
		expect(target.slice(0, 4)).toEqual([null, null, null, null])
		expect(target.slice(4, 9)).toEqual([
			{ path: 'src/a.ts', side: 'new', line: 10 },
			{ path: 'src/a.ts', side: 'old', line: 11 },
			{ path: 'src/a.ts', side: 'new', line: 11 },
			{ path: 'src/a.ts', side: 'new', line: 12 },
			{ path: 'src/a.ts', side: 'new', line: 13 },
		])
		expect(target[13]).toEqual({ path: 'gone.ts', side: 'old', line: 1 })
	})
})

describe('extendSelection', () => {
	const at = (line: number, side: 'new' | 'old' = 'new', path = 'a.ts') => ({
		path,
		side,
		line,
	})

	it('selects one line on a click and drops it on a second click', () => {
		const one = extendSelection(null, at(4), false)
		expect(one).toEqual({
			path: 'a.ts',
			side: 'new',
			anchor: 4,
			start: 4,
			end: 4,
		})
		expect(extendSelection(one, at(4), false)).toBeNull()
	})

	it('extends from the anchor on a shift-click, in either direction', () => {
		const one = extendSelection(null, at(4), false)
		const down = extendSelection(one, at(7), true)
		expect(down).toMatchObject({ start: 4, end: 7, anchor: 4 })
		expect(extendSelection(down, at(2), true)).toMatchObject({
			start: 2,
			end: 4,
			anchor: 4,
		})
	})

	it('starts over when the shift-click lands on another file or side', () => {
		const one = extendSelection(null, at(4), false)
		expect(extendSelection(one, at(6, 'old'), true)).toMatchObject({
			side: 'old',
			start: 6,
			end: 6,
		})
		expect(extendSelection(one, at(6, 'new', 'b.ts'), true)).toMatchObject({
			path: 'b.ts',
			start: 6,
		})
	})

	it('tells whether a line is selected', () => {
		const range = extendSelection(
			extendSelection(null, at(4), false),
			at(6),
			true,
		)
		expect(inSelection(range, at(5))).toBe(true)
		expect(inSelection(range, at(5, 'old'))).toBe(false)
		expect(inSelection(range, at(7))).toBe(false)
		expect(inSelection(null, at(5))).toBe(false)
	})
})

describe('anchorLabel', () => {
	it('names the file, the lines and the side like the message to the agent', () => {
		expect(
			anchorLabel({
				path: 'src/a.ts',
				start_line: 10,
				end_line: 12,
				side: 'new',
			}),
		).toBe('src/a.ts lignes 10-12 (côté nouveau)')
		expect(
			anchorLabel({ path: 'b.ts', start_line: 3, end_line: 3, side: 'old' }),
		).toBe('b.ts ligne 3 (côté ancien)')
	})
})

describe('notesEndingAt', () => {
	const note = (
		path: string,
		start: number,
		end: number,
		status: 'draft' | 'sent' | 'resolved',
	) => ({
		path,
		start_line: start,
		end_line: end,
		side: 'new' as const,
		status,
	})

	it('places a sent or draft note under the last line of its range', () => {
		const notes = [
			note('a.ts', 2, 4, 'sent'),
			note('a.ts', 4, 4, 'draft'),
			note('a.ts', 1, 4, 'resolved'),
			note('b.ts', 2, 4, 'sent'),
		]
		expect(
			notesEndingAt(notes, { path: 'a.ts', side: 'new', line: 4 }),
		).toEqual([notes[0], notes[1]])
		expect(
			notesEndingAt(notes, { path: 'a.ts', side: 'old', line: 4 }),
		).toEqual([])
		expect(
			notesEndingAt(notes, { path: 'a.ts', side: 'new', line: 3 }),
		).toEqual([])
	})
})

describe('sendLabel', () => {
	it('counts the notes', () => {
		expect(sendLabel(1)).toBe("Envoyer 1 note à l'agent")
		expect(sendLabel(3)).toBe("Envoyer 3 notes à l'agent")
	})
})
