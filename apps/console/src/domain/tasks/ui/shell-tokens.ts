export type ShellTokenKind =
	| 'command'
	| 'flag'
	| 'string'
	| 'variable'
	| 'operator'
	| 'comment'
	| 'text'

export interface ShellToken {
	kind: ShellTokenKind
	text: string
}

const OPERATORS = ['&&', '||', '|', ';', '>>', '>', '<', '&']

function quoted(source: string, start: number): number {
	const quote = source[start]
	let index = start + 1
	while (index < source.length && source[index] !== quote) {
		index += source[index] === '\\' && quote === '"' ? 2 : 1
	}
	return Math.min(index + 1, source.length)
}

/**
 * Découpe une ligne de commande pour la colorer : assez pour distinguer le
 * nom de la commande, ses options, ses chaînes et ses variables, sans
 * prétendre analyser le shell.
 */
export function tokenizeShell(source: string): ShellToken[] {
	const tokens: ShellToken[] = []
	let expectCommand = true
	let index = 0
	const push = (kind: ShellTokenKind, text: string) => {
		const last = tokens[tokens.length - 1]
		if (last && last.kind === kind && kind === 'text') last.text += text
		else tokens.push({ kind, text })
	}
	while (index < source.length) {
		const char = source[index] as string
		if (/\s/.test(char)) {
			let end = index
			while (end < source.length && /\s/.test(source[end] as string)) end += 1
			push('text', source.slice(index, end))
			index = end
			continue
		}
		if (
			char === '#' &&
			(index === 0 || /\s/.test(source[index - 1] as string))
		) {
			let end = source.indexOf('\n', index)
			if (end < 0) end = source.length
			push('comment', source.slice(index, end))
			index = end
			continue
		}
		const operator = OPERATORS.find((op) => source.startsWith(op, index))
		if (operator) {
			push('operator', operator)
			expectCommand = operator !== '>' && operator !== '>>' && operator !== '<'
			index += operator.length
			continue
		}
		if (char === '"' || char === "'") {
			const end = quoted(source, index)
			push('string', source.slice(index, end))
			index = end
			expectCommand = false
			continue
		}
		let end = index
		while (
			end < source.length &&
			!/\s/.test(source[end] as string) &&
			!OPERATORS.some((op) => source.startsWith(op, end)) &&
			source[end] !== '"' &&
			source[end] !== "'"
		) {
			end += 1
		}
		if (end === index) end = index + 1
		const word = source.slice(index, end)
		if (word.startsWith('$')) push('variable', word)
		else if (expectCommand && !word.includes('=')) push('command', word)
		else if (word.startsWith('-') && word.length > 1) push('flag', word)
		else push('text', word)
		if (!word.includes('=') || !expectCommand) expectCommand = false
		index = end
	}
	return tokens
}
