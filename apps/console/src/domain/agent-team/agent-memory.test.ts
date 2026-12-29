import { describe, expect, it } from 'vitest'
import {
	describeMemoryError,
	memoryAuthor,
	memoryLines,
	withoutLine,
} from '#/domain/agent-team/agent-memory'

const MEMORY =
	'# Notes\n\n## Appris automatiquement\n- Tests : `make test`\n- Commits en anglais\n'

describe('memoryLines', () => {
	it('lists the lines that hold text, with their place in the memory', () => {
		expect(memoryLines(MEMORY)).toEqual([
			{ index: 0, text: '# Notes' },
			{ index: 2, text: '## Appris automatiquement' },
			{ index: 3, text: '- Tests : `make test`' },
			{ index: 4, text: '- Commits en anglais' },
		])
	})

	it('has no line for an empty memory', () => {
		expect(memoryLines('')).toEqual([])
		expect(memoryLines(' \n\t\n')).toEqual([])
	})
})

describe('withoutLine', () => {
	it('removes only the chosen line and keeps the rest as written', () => {
		expect(withoutLine(MEMORY, 3)).toBe(
			'# Notes\n\n## Appris automatiquement\n- Commits en anglais\n',
		)
	})

	it('removes the one line that repeats another at its own place', () => {
		expect(withoutLine('- a\n- a\n- b', 1)).toBe('- a\n- b')
	})

	it('leaves the memory as it is for a line it does not have', () => {
		expect(withoutLine(MEMORY, 42)).toBe(MEMORY)
		expect(withoutLine(MEMORY, -1)).toBe(MEMORY)
	})
})

describe('memoryAuthor', () => {
	it('names a run for the facts it added', () => {
		expect(memoryAuthor('agent:0190-run')).toBe('une exécution')
		expect(memoryAuthor('user-1')).toBe('user-1')
	})
})

describe('describeMemoryError', () => {
	it('explains a refused memory', () => {
		expect(describeMemoryError({ status: 422 })).toContain('8000 caractères')
		expect(describeMemoryError({ status: 403 })).toContain('administrateurs')
		expect(describeMemoryError(new Error('x'))).toContain('Réessaie')
	})
})
