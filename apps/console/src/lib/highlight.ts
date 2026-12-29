import type { HighlighterCore, LanguageRegistration } from '@shikijs/core'

type Grammar = { default: LanguageRegistration[] }

const GRAMMARS = {
	bash: () => import('@shikijs/langs/bash'),
	c: () => import('@shikijs/langs/c'),
	cpp: () => import('@shikijs/langs/cpp'),
	csharp: () => import('@shikijs/langs/csharp'),
	css: () => import('@shikijs/langs/css'),
	dart: () => import('@shikijs/langs/dart'),
	diff: () => import('@shikijs/langs/diff'),
	docker: () => import('@shikijs/langs/docker'),
	elixir: () => import('@shikijs/langs/elixir'),
	go: () => import('@shikijs/langs/go'),
	graphql: () => import('@shikijs/langs/graphql'),
	groovy: () => import('@shikijs/langs/groovy'),
	hcl: () => import('@shikijs/langs/hcl'),
	html: () => import('@shikijs/langs/html'),
	ini: () => import('@shikijs/langs/ini'),
	java: () => import('@shikijs/langs/java'),
	javascript: () => import('@shikijs/langs/javascript'),
	json: () => import('@shikijs/langs/json'),
	jsonc: () => import('@shikijs/langs/jsonc'),
	jsx: () => import('@shikijs/langs/jsx'),
	kotlin: () => import('@shikijs/langs/kotlin'),
	lua: () => import('@shikijs/langs/lua'),
	make: () => import('@shikijs/langs/make'),
	markdown: () => import('@shikijs/langs/markdown'),
	nginx: () => import('@shikijs/langs/nginx'),
	php: () => import('@shikijs/langs/php'),
	powershell: () => import('@shikijs/langs/powershell'),
	proto: () => import('@shikijs/langs/proto'),
	python: () => import('@shikijs/langs/python'),
	ruby: () => import('@shikijs/langs/ruby'),
	rust: () => import('@shikijs/langs/rust'),
	scala: () => import('@shikijs/langs/scala'),
	scss: () => import('@shikijs/langs/scss'),
	shellsession: () => import('@shikijs/langs/shellsession'),
	sql: () => import('@shikijs/langs/sql'),
	svelte: () => import('@shikijs/langs/svelte'),
	swift: () => import('@shikijs/langs/swift'),
	terraform: () => import('@shikijs/langs/terraform'),
	toml: () => import('@shikijs/langs/toml'),
	tsx: () => import('@shikijs/langs/tsx'),
	typescript: () => import('@shikijs/langs/typescript'),
	vue: () => import('@shikijs/langs/vue'),
	xml: () => import('@shikijs/langs/xml'),
	yaml: () => import('@shikijs/langs/yaml'),
} satisfies Record<string, () => Promise<Grammar>>

export type Language = keyof typeof GRAMMARS

const ALIASES: Readonly<Record<string, Language>> = {
	'c#': 'csharp',
	'c++': 'cpp',
	cjs: 'javascript',
	console: 'shellsession',
	cs: 'csharp',
	dockerfile: 'docker',
	ex: 'elixir',
	exs: 'elixir',
	golang: 'go',
	gql: 'graphql',
	h: 'c',
	hpp: 'cpp',
	htm: 'html',
	js: 'javascript',
	json5: 'jsonc',
	kt: 'kotlin',
	kts: 'kotlin',
	makefile: 'make',
	md: 'markdown',
	mjs: 'javascript',
	mts: 'typescript',
	patch: 'diff',
	properties: 'ini',
	protobuf: 'proto',
	ps1: 'powershell',
	py: 'python',
	rb: 'ruby',
	rs: 'rust',
	sass: 'scss',
	sh: 'bash',
	shell: 'bash',
	svg: 'xml',
	tf: 'terraform',
	ts: 'typescript',
	yml: 'yaml',
	zsh: 'bash',
}

const THEMES = { light: 'github-light', dark: 'catppuccin-frappe' } as const
const VARIABLE_PREFIX = '--code-'
const MAX_CHARACTERS = 50_000
const MAX_LINE_CHARACTERS = 2_000

export interface CodeToken {
	text: string
	offset: number
	style?: Readonly<Record<string, string>>
}

export function languageOf(name: string | undefined): Language | null {
	const id = name?.toLowerCase() ?? ''
	if (Object.hasOwn(GRAMMARS, id)) return id as Language
	return Object.hasOwn(ALIASES, id) ? (ALIASES[id] ?? null) : null
}

let highlighter: HighlighterCore | null = null
let starting: Promise<HighlighterCore> | null = null
const ready = new Set<Language>()

async function start(): Promise<HighlighterCore> {
	const [core, engine, light, dark] = await Promise.all([
		import('@shikijs/core'),
		import('@shikijs/engine-javascript'),
		import('@shikijs/themes/github-light'),
		import('@shikijs/themes/catppuccin-frappe'),
	])
	return core.createHighlighterCore({
		themes: [light.default, dark.default],
		langs: [],
		engine: engine.createJavaScriptRegexEngine({ forgiving: true }),
	})
}

export function isLoaded(language: Language): boolean {
	return ready.has(language)
}

export async function loadLanguage(language: Language): Promise<void> {
	if (ready.has(language)) return
	starting ??= start().catch((error: unknown) => {
		starting = null
		throw error
	})
	const [loaded, grammar] = await Promise.all([starting, GRAMMARS[language]()])
	await loaded.loadLanguage(grammar.default)
	highlighter = loaded
	ready.add(language)
}

export function tokensOf(code: string, language: Language): CodeToken[] | null {
	if (!highlighter || !ready.has(language) || code.length > MAX_CHARACTERS)
		return null
	const { tokens: lines } = highlighter.codeToTokens(code, {
		lang: language,
		themes: THEMES,
		defaultColor: false,
		cssVariablePrefix: VARIABLE_PREFIX,
		tokenizeMaxLineLength: MAX_LINE_CHARACTERS,
	})
	const tokens: CodeToken[] = []
	let end = 0
	for (const token of lines.flat()) {
		if (token.offset > end)
			tokens.push({ text: code.slice(end, token.offset), offset: end })
		tokens.push({
			text: token.content,
			offset: token.offset,
			...(token.htmlStyle ? { style: token.htmlStyle } : {}),
		})
		end = token.offset + token.content.length
	}
	if (end < code.length) tokens.push({ text: code.slice(end), offset: end })
	return tokens
}
