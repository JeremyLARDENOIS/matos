import { render, waitFor } from '@testing-library/react'
import { describe, expect, it } from 'vitest'
import { HighlightedCode } from '#/components/highlighted-code'
import { Markdown } from '#/components/markdown'
import { languageOf, loadLanguage, tokensOf } from '#/lib/highlight'

const DART = `class Compteur {
  // Compte les clics
  final int depart = 42;

  String get nom => 'compteur';
}
`

function colorsOf(
	container: HTMLElement,
	text: string,
): [light: string, dark: string] | undefined {
	const span = [...container.querySelectorAll('span')].find(
		(span) => span.textContent?.trim() === text,
	)
	return (
		span && [
			span.style.getPropertyValue('--code-light'),
			span.style.getPropertyValue('--code-dark'),
		]
	)
}

describe('languageOf', () => {
	it.each([
		['dart', 'dart'],
		['Dart', 'dart'],
		['rs', 'rust'],
		['c++', 'cpp'],
		['yml', 'yaml'],
		['sh', 'bash'],
		['brainfuck', null],
		['constructor', null],
		['', null],
		[undefined, null],
	] as const)('reads %s as %s', (name, language) => {
		expect(languageOf(name)).toBe(language)
	})
})

describe('tokensOf', () => {
	it.each([
		['dart', DART],
		['markdown', '# Titre\r\n\r\nUn `mot`\r\n'],
		['json', '\n\n{"a": [1, true, null]}\n\n'],
		['yaml', `cle: ${'x'.repeat(3000)}\nautre: 1`],
	] as const)('keeps every character of a %s block', async (lang, code) => {
		await loadLanguage(lang)
		const tokens = tokensOf(code, lang) ?? []
		expect(tokens.map((token) => token.text).join('')).toBe(code)
		expect(new Set(tokens.map((token) => token.offset)).size).toBe(
			tokens.length,
		)
	})

	it('leaves a very long block plain', async () => {
		await loadLanguage('json')
		expect(tokensOf(`"${'a'.repeat(60_000)}"`, 'json')).toBeNull()
	})
})

describe('HighlightedCode', () => {
	it('shows the text at once, then colours it with both themes', async () => {
		const { container } = render(<HighlightedCode code={DART} lang="dart" />)
		expect(container.textContent).toBe(DART)
		await waitFor(() =>
			expect(colorsOf(container, 'class')).toEqual(['#D73A49', '#CA9EE6']),
		)
		expect(colorsOf(container, '// Compte les clics')).toEqual([
			'#6A737D',
			'#949CBB',
		])
		expect(colorsOf(container, '42')).toEqual(['#005CC5', '#EF9F76'])
		expect(container.textContent).toBe(DART)
	})

	it('leaves an unknown language and a fence without one plain', () => {
		for (const lang of ['klingon', undefined]) {
			const { container } = render(
				<HighlightedCode code="class A" lang={lang} />,
			)
			expect(container.innerHTML).toBe('<code>class A</code>')
		}
	})

	it('colours a fence of a Markdown message and keeps its markup as text', async () => {
		const html = '<img src="x" onerror="alert(1)">'
		const { container } = render(
			<Markdown source={`\`\`\`html\n${html}\n\`\`\``} />,
		)
		await waitFor(() =>
			expect(container.querySelector('pre span')).not.toBeNull(),
		)
		expect(container.querySelector('img')).toBeNull()
		expect(container.querySelector('pre')?.textContent).toBe(html)
	})
})
