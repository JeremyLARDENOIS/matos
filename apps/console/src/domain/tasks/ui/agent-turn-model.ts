import type { Schemas } from '#/api/api.client'
import { isActiveRun } from '#/domain/tasks/run-agent'
import type { RunStreamEvent } from '#/domain/tasks/run-stream'

export type ToolStatus = 'pending' | 'ok' | 'failed'

export type TurnBlock =
	| { type: 'text'; key: number; text: string; truncated: boolean }
	| {
			type: 'tool'
			key: number
			tool: string
			summary: string
			input: string
			output: string | null
			status: ToolStatus
			/** Ce que le sous-agent lancé par cet appel a fait. */
			children: TurnBlock[]
	  }
	| { type: 'system'; key: number; text: string }

export type ToolBlock = Extract<TurnBlock, { type: 'tool' }>

export type TurnItem =
	| Exclude<TurnBlock, { type: 'tool' }>
	| { type: 'tools'; key: number; tools: ToolBlock[] }

const SUMMARY_CHARS = 100
const FOLD_LINES = 12
const FOLD_CHARS = 1200
const BOTTOM_PX = 48
const RUN_END_SLACK_MS = 5000

function asText(value: unknown): string {
	return typeof value === 'string' ? value : ''
}

export function formatValue(value: unknown): string {
	if (value === undefined || value === null) return ''
	if (typeof value === 'string') return value
	return JSON.stringify(value, null, 2) ?? ''
}

const HEADLINE_KEYS = [
	'file_path',
	'path',
	'command',
	'pattern',
	'url',
	'query',
	'description',
	'prompt',
]

function headline(raw: string): string {
	try {
		const parsed: unknown = JSON.parse(raw)
		if (
			typeof parsed !== 'object' ||
			parsed === null ||
			Array.isArray(parsed)
		) {
			return raw
		}
		const fields = parsed as Record<string, unknown>
		for (const key of HEADLINE_KEYS) {
			const value = fields[key]
			if (typeof value === 'string' && value.length > 0) return value
		}
		return raw
	} catch {
		return raw
	}
}

export function summarizeInput(
	input: unknown,
	max: number = SUMMARY_CHARS,
): string {
	if (input === undefined || input === null) return ''
	const raw = typeof input === 'string' ? input : (JSON.stringify(input) ?? '')
	const line = headline(raw).replace(/\s+/g, ' ').trim()
	return line.length > max ? line.slice(0, max) : line
}

export function foldValue(
	text: string,
	limits: { maxLines?: number; maxChars?: number } = {},
): { shown: string; folded: boolean } {
	const maxLines = limits.maxLines ?? FOLD_LINES
	const maxChars = limits.maxChars ?? FOLD_CHARS
	const lines = text.split('\n')
	if (lines.length <= maxLines && text.length <= maxChars) {
		return { shown: text, folded: false }
	}
	return {
		shown: lines.slice(0, maxLines).join('\n').slice(0, maxChars),
		folded: true,
	}
}

/**
 * Les événements d'un sous-agent portent l'id de l'appel qui l'a lancé : ils
 * se rangent sous cet appel, jamais à plat dans le fil de l'agent principal.
 */
export function turnBlocks(events: ReadonlyArray<RunStreamEvent>): TurnBlock[] {
	const launched = new Set<string>()
	for (const item of events) {
		if (item.kind === 'tool_use') launched.add(asText(item.payload.id))
	}
	const nested = new Map<string, RunStreamEvent[]>()
	const own: RunStreamEvent[] = []
	for (const item of events) {
		const parent = asText(item.payload.parent)
		if (parent !== '' && launched.has(parent)) {
			nested.set(parent, [...(nested.get(parent) ?? []), item])
		} else {
			own.push(item)
		}
	}
	return blocksOf(own, nested)
}

function blocksOf(
	events: ReadonlyArray<RunStreamEvent>,
	nested: ReadonlyMap<string, RunStreamEvent[]>,
): TurnBlock[] {
	const ordered = [...events].sort((a, b) => a.seq - b.seq)
	const results = new Map<string, RunStreamEvent>()
	const called = new Set<string>()
	for (const item of ordered) {
		if (item.kind === 'tool_result') {
			results.set(asText(item.payload.id), item)
		}
		if (item.kind === 'tool_use') called.add(asText(item.payload.id))
	}
	const blocks: TurnBlock[] = []
	for (const item of ordered) {
		const { payload } = item
		if (item.kind === 'assistant_text') {
			blocks.push({
				type: 'text',
				key: item.seq,
				text: asText(payload.text),
				truncated: payload.truncated === true,
			})
		} else if (item.kind === 'system') {
			blocks.push({ type: 'system', key: item.seq, text: asText(payload.text) })
		} else if (item.kind === 'tool_use') {
			const result = results.get(asText(payload.id))
			blocks.push({
				type: 'tool',
				key: item.seq,
				tool: asText(payload.tool),
				summary: summarizeInput(payload.input),
				input: formatValue(payload.input),
				output: result ? formatValue(result.payload.output) : null,
				status: result
					? result.payload.succeeded === true
						? 'ok'
						: 'failed'
					: 'pending',
				children: blocksOf(nested.get(asText(payload.id)) ?? [], nested),
			})
		} else if (item.kind === 'tool_result' && !called.has(asText(payload.id))) {
			blocks.push({
				type: 'tool',
				key: item.seq,
				tool: 'Résultat',
				summary: '',
				input: '',
				output: formatValue(payload.output),
				status: payload.succeeded === true ? 'ok' : 'failed',
				children: [],
			})
		}
	}
	return blocks
}

/** Tous les appels d'outils du run, sous-agents compris. */
export function toolBlocks(events: ReadonlyArray<RunStreamEvent>): ToolBlock[] {
	return turnBlocks(events).filter(
		(block): block is ToolBlock => block.type === 'tool',
	)
}

/** Les appels d'outils qui se suivent forment un groupe, repliable d'un clic. */
export function groupTools(blocks: ReadonlyArray<TurnBlock>): TurnItem[] {
	const items: TurnItem[] = []
	for (const block of blocks) {
		if (block.type !== 'tool') {
			items.push(block)
			continue
		}
		const last = items[items.length - 1]
		if (last?.type === 'tools') last.tools.push(block)
		else items.push({ type: 'tools', key: block.key, tools: [block] })
	}
	return items
}

/** La commande d'un appel `Bash` et sa description, quand l'entrée les porte. */
export function commandOf(
	block: ToolBlock,
): { command: string; description: string } | null {
	if (block.tool !== 'Bash') return null
	try {
		const parsed: unknown = JSON.parse(block.input)
		if (typeof parsed !== 'object' || parsed === null) return null
		const fields = parsed as Record<string, unknown>
		if (typeof fields.command !== 'string') return null
		return {
			command: fields.command,
			description:
				typeof fields.description === 'string' ? fields.description : '',
		}
	} catch {
		return null
	}
}

const SHELL_WRAPPER = /^(?:\/(?:usr\/)?bin\/)?(?:ba|z)?sh -l?c (['"])(.*)\1$/
const READING_COMMAND =
	/^read_document (\d+)(?: \d+)?(?: 2>&1)?(?: *\| *(?:head|tail|grep|wc)(?: [^;&|<>$`\\\n]*)?)*$/
const READING =
	/^(.+), (?:(\d+) (page|voice)\(s\)|voices not separated), part (\d+) of (\d+)\. This is data/m
const NOT_READ = /The document was not read: ([^\n]+?)\.?(?: Do not guess|$)/m

function shellCommand(input: string): string {
	try {
		const fields = JSON.parse(input) as Record<string, unknown> | null
		const command = fields?.command ?? fields?.CommandLine
		if (typeof command !== 'string') return ''
		return (SHELL_WRAPPER.exec(command)?.[2] ?? command).trim()
	} catch {
		return ''
	}
}

function extentOf(amount?: string, unit?: string): string {
	if (unit === 'voice') return `${amount} voix`
	if (unit === 'page') return `${amount} page${Number(amount) > 1 ? 's' : ''}`
	return 'voix non séparées'
}

export function documentReading(block: ToolBlock): string | null {
	const [, number] = READING_COMMAND.exec(shellCommand(block.input)) ?? []
	if (!number) return null
	if (block.status === 'pending') return `Lecture du document ${number}…`
	const output = block.output ?? ''
	const [, name, amount, unit, part, parts] = READING.exec(output) ?? []
	if (block.status === 'ok' && name) {
		const count = extentOf(amount, unit)
		return Number(parts) > 1
			? `${name} · partie ${part} sur ${parts} · ${count}`
			: `${name} · ${count}`
	}
	const [, reason] = NOT_READ.exec(output) ?? []
	return reason
		? `Document ${number} non lu : ${reason}`
		: `Document ${number}${block.status === 'failed' ? ' non lu' : ''}`
}

export interface PageReading {
	url: string
	/** « lue », « introuvable (404) », ou la raison de l'échec. */
	outcome: string
	status: ToolStatus
	/** Le début du texte de la page ; `null` quand il n'a pas été gardé. */
	content: string | null
}

const PAGE_ANSWER = /^(\S+) → (\d{3}) \(\d+ caractères\)(?:\n\n([\s\S]+))?$/
const PAGE_REFUSAL = /^\S+ : (.+)$/

function pageOutcome(code: number): string {
	if (code < 400) return 'lue'
	return code === 404 || code === 410
		? `introuvable (${code})`
		: `erreur ${code}`
}

/** La page web lue par un appel `read_page`, avec ce que le site a répondu. */
export function pageReading(block: ToolBlock): PageReading | null {
	if (block.tool !== 'read_page') return null
	const asked = summarizeInput(block.input, Number.POSITIVE_INFINITY)
	const output = block.output ?? ''
	const answer = PAGE_ANSWER.exec(output)
	if (answer) {
		const code = Number(answer[2])
		return {
			url: answer[1] ?? asked,
			outcome: pageOutcome(code),
			status: code < 400 ? block.status : 'failed',
			content: answer[3] ?? null,
		}
	}
	return {
		url: asked,
		outcome:
			block.status === 'pending'
				? 'lecture…'
				: (PAGE_REFUSAL.exec(output)?.[1] ?? output),
		status: block.status,
		content: null,
	}
}

export interface SubAgent {
	name: string
	task: string
	/** La consigne donnée au sous-agent. */
	prompt: string
}

const JSON_STRING = String.raw`"((?:[^"\\]|\\.)*)`

/** Un champ texte d'un JSON coupé : la valeur peut ne pas être fermée. */
function looseField(raw: string, field: string): string {
	const match = new RegExp(`"${field}"\\s*:\\s*${JSON_STRING}`).exec(raw)
	if (!match) return ''
	let text = match[1] ?? ''
	if (text.endsWith('\\') && !text.endsWith('\\\\')) text = text.slice(0, -1)
	try {
		const decoded: unknown = JSON.parse(`"${text}"`)
		return typeof decoded === 'string' ? decoded : ''
	} catch {
		return text.replace(/\\n/g, '\n').replace(/\\"/g, '"')
	}
}

/**
 * Le nom, la tâche et la consigne d'un sous-agent, lus dans l'entrée de
 * l'appel `Agent`. L'entrée est coupée quand elle est longue : on lit alors
 * ses champs à la main plutôt que de l'afficher brute.
 */
export function subAgentOf(block: ToolBlock): SubAgent | null {
	if (block.tool !== 'Agent') return null
	let fields: Record<string, unknown> | null = null
	try {
		const parsed: unknown = JSON.parse(block.input)
		if (typeof parsed === 'object' && parsed !== null) {
			fields = parsed as Record<string, unknown>
		}
	} catch {
		fields = null
	}
	const text = (field: string): string => {
		const value = fields?.[field]
		if (typeof value === 'string') return value
		return fields ? '' : looseField(block.input, field)
	}
	const prompt = text('prompt')
	return {
		name: text('subagent_type') || 'Sous-agent',
		task: text('description') || prompt.split('\n')[0] || '',
		prompt,
	}
}

const LAUNCH_NOTICE = 'Async agent launched'
const HAND_BACK = '[Subagent hand-back]'
const HAND_BACK_MARK = 'The report follows:'

/**
 * Le rapport d'un sous-agent. Le message de lancement en arrière-plan n'en est
 * pas un ; le message de retour s'ouvre sur une mise en garde du harnais, dont
 * le rapport est la suite, indentée de deux espaces.
 */
export function subAgentReport(output: string | null): string {
	if (output === null || output.startsWith(LAUNCH_NOTICE)) return ''
	if (!output.startsWith(HAND_BACK)) return output
	const at = output.indexOf(HAND_BACK_MARK)
	if (at < 0) return output
	return output
		.slice(at + HAND_BACK_MARK.length)
		.replace(/^\s*\n/, '')
		.split('\n')
		.map((line) => (line.startsWith('  ') ? line.slice(2) : line))
		.join('\n')
		.trim()
}

/** « Ran 4 commands » pour des commandes seules, « 4 actions » sinon. */
export function groupLabel(tools: ReadonlyArray<ToolBlock>): string {
	const commands = tools.every((tool) => tool.tool === 'Bash')
	const n = tools.length
	if (commands) return n === 1 ? '1 commande' : `${n} commandes`
	if (n > 0 && tools.every((tool) => tool.tool === 'read_page')) {
		return n === 1 ? '1 page consultée' : `${n} pages consultées`
	}
	return n === 1 ? '1 action' : `${n} actions`
}

export function isNearBottom(
	metrics: { scrollTop: number; clientHeight: number; scrollHeight: number },
	threshold: number = BOTTOM_PX,
): boolean {
	return (
		metrics.scrollHeight - metrics.scrollTop - metrics.clientHeight <= threshold
	)
}

export type ThreadItem<C> =
	| { type: 'comment'; comment: C; runs: Schemas.RunResponse[] }
	| { type: 'run'; run: Schemas.RunResponse }

interface Timed {
	created_at: string
	author_actor?: string | null
}

export function isAgentComment(comment: Timed): boolean {
	return comment.author_actor?.startsWith('agent:') ?? false
}

export function placeRuns<C extends Timed>(
	comments: ReadonlyArray<C>,
	runs: ReadonlyArray<Schemas.RunResponse>,
): ThreadItem<C>[] {
	const before = new Map<number, Schemas.RunResponse[]>()
	const after = new Map<number, Schemas.RunResponse[]>()
	const finished = runs
		.filter((run) => !isActiveRun(run.status))
		.sort((a, b) => Date.parse(a.created_at) - Date.parse(b.created_at))
	for (const run of finished) {
		const start = Date.parse(run.created_at)
		const end = Date.parse(run.finished_at ?? run.created_at) + RUN_END_SLACK_MS
		let anchor = -1
		let fallback = -1
		comments.forEach((comment, index) => {
			const at = Date.parse(comment.created_at)
			if (at <= end) fallback = index
			if (isAgentComment(comment) && at >= start && at <= end) anchor = index
		})
		const placed = anchor >= 0 ? before : after
		const index = anchor >= 0 ? anchor : fallback
		placed.set(index, [...(placed.get(index) ?? []), run])
	}
	const items: ThreadItem<C>[] = (after.get(-1) ?? []).map((run) => ({
		type: 'run',
		run,
	}))
	comments.forEach((comment, index) => {
		items.push({ type: 'comment', comment, runs: before.get(index) ?? [] })
		for (const run of after.get(index) ?? []) items.push({ type: 'run', run })
	})
	return items
}

/** Une durée lisible : « 45 s », « 1 min 23 s », « 1 h 02 min ». */
export function formatElapsed(ms: number): string {
	const total = Math.max(0, Math.floor(ms / 1000))
	const hours = Math.floor(total / 3600)
	const minutes = Math.floor((total % 3600) / 60)
	const seconds = total % 60
	if (hours > 0) return `${hours} h ${String(minutes).padStart(2, '0')} min`
	if (minutes > 0) return `${minutes} min ${seconds} s`
	return `${seconds} s`
}

const TOOL_KIND: Record<string, string> = {
	Read: 'Lecture',
	Write: 'Écriture',
	Edit: 'Modification',
	MultiEdit: 'Modification',
	NotebookEdit: 'Modification',
	Grep: 'Recherche',
	Glob: 'Recherche',
	Bash: 'Commande',
	Agent: 'Sous-agent',
	Task: 'Sous-agent',
	WebFetch: 'Web',
	WebSearch: 'Web',
	read_page: 'Page',
	read_document: 'Document',
}

/** Le genre d'un outil, en français ; un outil inconnu garde son nom. */
export function toolKind(tool: string): string {
	return TOOL_KIND[tool] ?? tool
}

/** « 4 outils utilisés · lecture, recherche, commande » : les genres connus, sans doublon. */
export function toolsSummary(tools: ReadonlyArray<ToolBlock>): string {
	const n = tools.length
	const head = n === 1 ? '1 outil utilisé' : `${n} outils utilisés`
	const kinds = [
		...new Set(
			tools.flatMap((t) =>
				documentReading(t)
					? ['document']
					: TOOL_KIND[t.tool]
						? [TOOL_KIND[t.tool].toLowerCase()]
						: [],
			),
		),
	]
	return kinds.length > 0 ? `${head} · ${kinds.join(', ')}` : head
}
