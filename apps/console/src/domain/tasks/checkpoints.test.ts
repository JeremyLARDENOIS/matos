import { describe, expect, it } from 'vitest'
import { parsePatch, stepLabel } from '#/domain/tasks/checkpoints'

describe('parsePatch', () => {
	it('classifies unified diff lines', () => {
		const lines = parsePatch(
			'--- a/x\n+++ b/x\n@@ -1 +1 @@\n-old\n+new\n same\n',
		)
		expect(lines.map((l) => l.kind)).toEqual([
			'meta',
			'meta',
			'hunk',
			'remove',
			'add',
			'context',
		])
	})

	it('returns nothing for an empty patch', () => {
		expect(parsePatch('')).toEqual([])
	})
})

describe('stepLabel', () => {
	it('summarises a step', () => {
		expect(
			stepLabel({
				seq: 2,
				tool: 'Edit',
				insertions: 3,
				deletions: 1,
				files: ['a', 'b'],
			}),
		).toBe('Étape 2 · Edit · +3 −1 · 2 fichiers')
	})

	it('uses the singular for one file', () => {
		expect(
			stepLabel({
				seq: 1,
				tool: 'Write',
				insertions: 0,
				deletions: 0,
				files: ['a'],
			}),
		).toBe('Étape 1 · Write · +0 −0 · 1 fichier')
	})
})
