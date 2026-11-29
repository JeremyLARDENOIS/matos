import { describe, expect, it } from 'vitest'
import { tokenizeShell } from '#/domain/tasks/ui/shell-tokens'

const kinds = (source: string) =>
	tokenizeShell(source)
		.filter((token) => token.kind !== 'text')
		.map((token) => `${token.kind}:${token.text}`)

describe('tokenizeShell', () => {
	it('tells the command from its flags, strings and variables', () => {
		expect(kinds('grep -rn "fn died" $DIR src')).toEqual([
			'command:grep',
			'flag:-rn',
			'string:"fn died"',
			'variable:$DIR',
		])
	})

	it('starts a new command after an operator', () => {
		expect(kinds('cd repo && ls -la | head')).toEqual([
			'command:cd',
			'operator:&&',
			'command:ls',
			'flag:-la',
			'operator:|',
			'command:head',
		])
	})

	it('marks a comment and keeps every character', () => {
		const source = "echo 'a b' # fin"
		expect(kinds(source)).toEqual([
			'command:echo',
			"string:'a b'",
			'comment:# fin',
		])
		expect(
			tokenizeShell(source)
				.map((token) => token.text)
				.join(''),
		).toBe(source)
	})

	it('does not make a command of a variable assignment', () => {
		expect(kinds('R=$(ls) cargo test')).toEqual(['command:cargo'])
	})
})
