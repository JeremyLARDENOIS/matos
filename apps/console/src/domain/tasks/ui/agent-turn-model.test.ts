import { describe, expect, it } from 'vitest'
import type { RunStreamEvent } from '#/domain/tasks/run-stream'
import {
	commandOf,
	foldValue,
	formatValue,
	groupLabel,
	groupTools,
	isNearBottom,
	placeRuns,
	subAgentOf,
	subAgentReport,
	summarizeInput,
	turnBlocks,
} from '#/domain/tasks/ui/agent-turn-model'

const event = (
	seq: number,
	kind: RunStreamEvent['kind'],
	payload: Record<string, unknown>,
): RunStreamEvent => ({ seq, kind, payload, createdAt: '2026-11-01T00:00:00Z' })

describe('turnBlocks', () => {
	it('keeps the stream order and pairs a tool call with its result', () => {
		const blocks = turnBlocks([
			event(3, 'tool_result', { id: 't1', succeeded: true, output: 'ok' }),
			event(1, 'assistant_text', { text: 'Je regarde', truncated: false }),
			event(2, 'tool_use', { id: 't1', tool: 'lire', input: { chemin: 'a' } }),
			event(4, 'system', { text: 'Reprise' }),
		])
		expect(blocks.map((b) => b.type)).toEqual(['text', 'tool', 'system'])
		expect(blocks[1]).toMatchObject({
			type: 'tool',
			tool: 'lire',
			status: 'ok',
			output: 'ok',
		})
	})

	it('marks a call without result as pending and a failed result', () => {
		const blocks = turnBlocks([
			event(1, 'tool_use', { id: 'a', tool: 'x', input: {} }),
			event(2, 'tool_use', { id: 'b', tool: 'y', input: {} }),
			event(3, 'tool_result', { id: 'b', succeeded: false, output: 'boom' }),
		])
		expect(blocks.map((b) => b.type === 'tool' && b.status)).toEqual([
			'pending',
			'failed',
		])
	})

	it('keeps a result with no call as its own row', () => {
		const blocks = turnBlocks([
			event(1, 'tool_result', { id: 'z', succeeded: true, output: 'o' }),
		])
		expect(blocks).toHaveLength(1)
		expect(blocks[0]).toMatchObject({ type: 'tool', status: 'ok' })
	})

	it('carries the truncation flag of a text', () => {
		const [block] = turnBlocks([
			event(1, 'assistant_text', { text: 'a', truncated: true }),
		])
		expect(block).toMatchObject({ type: 'text', truncated: true })
	})
})

describe('values', () => {
	it('summarises an input on one line', () => {
		expect(summarizeInput({ a: 1 })).toBe('{"a":1}')
		expect(summarizeInput('x\ny')).toBe('x y')
		expect(summarizeInput({ t: 'x'.repeat(200) }, 20)).toHaveLength(20)
		expect(summarizeInput(undefined)).toBe('')
	})

	it('formats strings as is and others as JSON', () => {
		expect(formatValue('abc')).toBe('abc')
		expect(formatValue({ a: 1 })).toBe('{\n  "a": 1\n}')
		expect(formatValue(null)).toBe('')
	})

	it('folds a long value by lines or characters', () => {
		const lines = Array.from({ length: 30 }, (_, i) => `l${i}`).join('\n')
		const folded = foldValue(lines, { maxLines: 5, maxChars: 1000 })
		expect(folded.folded).toBe(true)
		expect(folded.shown.split('\n')).toHaveLength(5)
		expect(foldValue('court').folded).toBe(false)
		const chars = foldValue('x'.repeat(50), { maxLines: 10, maxChars: 20 })
		expect(chars.shown).toHaveLength(20)
		expect(chars.folded).toBe(true)
	})
})

describe('isNearBottom', () => {
	it('is true within the threshold and false above it', () => {
		expect(
			isNearBottom({ scrollTop: 900, clientHeight: 100, scrollHeight: 1000 }),
		).toBe(true)
		expect(
			isNearBottom({ scrollTop: 860, clientHeight: 100, scrollHeight: 1000 }),
		).toBe(true)
		expect(
			isNearBottom({ scrollTop: 500, clientHeight: 100, scrollHeight: 1000 }),
		).toBe(false)
		expect(
			isNearBottom({ scrollTop: 0, clientHeight: 0, scrollHeight: 0 }),
		).toBe(true)
	})
})

describe('placeRuns', () => {
	const comment = (id: string, at: string, actor: string | null) => ({
		id,
		author_subject: 'u',
		author_actor: actor,
		body: id,
		created_at: at,
	})
	const run = (id: string, created: string, finished: string | null) => ({
		id,
		status: 'succeeded' as const,
		created_at: created,
		finished_at: finished,
		initiated_by: 'u',
		pipeline: [],
	})

	it('attaches a finished run to the last agent comment of its window', () => {
		const items = placeRuns(
			[
				comment('h1', '2026-11-01T10:00:00Z', null),
				comment('a1', '2026-11-01T10:01:00Z', 'agent:lead'),
				comment('h2', '2026-11-01T10:02:00Z', null),
			],
			[run('r1', '2026-11-01T10:00:30Z', '2026-11-01T10:01:01Z')],
		)
		expect(
			items.map((i) =>
				i.type === 'run'
					? `run:${i.run.id}`
					: `${i.comment.id}:${i.runs.map((r) => r.id).join()}`,
			),
		).toEqual(['h1:', 'a1:r1', 'h2:'])
	})

	it('falls back to the last comment before the run ended', () => {
		const items = placeRuns(
			[
				comment('h1', '2026-11-01T10:00:00Z', null),
				comment('h2', '2026-11-01T10:05:00Z', null),
			],
			[run('r1', '2026-11-01T10:00:30Z', '2026-11-01T10:01:00Z')],
		)
		expect(items.map((i) => (i.type === 'run' ? 'run' : i.comment.id))).toEqual(
			['h1', 'run', 'h2'],
		)
	})

	it('ignores active runs', () => {
		const items = placeRuns(
			[],
			[{ ...run('r1', '2026-11-01T10:00:00Z', null), status: 'running' }],
		)
		expect(items).toEqual([])
	})
})

describe('summarizeInput headline', () => {
	it('shows the path of a file tool instead of its raw JSON', () => {
		expect(summarizeInput('{"file_path":"/workspace/repo/README.md"}')).toBe(
			'/workspace/repo/README.md',
		)
	})

	it('prefers the command, then falls back to the compact JSON', () => {
		expect(summarizeInput('{"command":"ls -la","timeout":5}')).toBe('ls -la')
		expect(summarizeInput('{"limit":5}')).toBe('{"limit":5}')
		expect(summarizeInput('not json')).toBe('not json')
	})
})

describe('groupTools', () => {
	const call = (seq: number, tool: string, input: Record<string, unknown>) =>
		event(seq, 'tool_use', { id: `t${seq}`, tool, input })

	it('groups the calls that follow each other and splits on text', () => {
		const items = groupTools(
			turnBlocks([
				call(1, 'Bash', { command: 'ls' }),
				call(2, 'Read', { file_path: 'a' }),
				event(3, 'assistant_text', { text: 'ok', truncated: false }),
				call(4, 'Bash', { command: 'pwd' }),
			]),
		)
		expect(items.map((item) => item.type)).toEqual(['tools', 'text', 'tools'])
		expect(items[0]?.type === 'tools' && items[0].tools).toHaveLength(2)
	})

	it('labels commands and other actions apart', () => {
		const blocks = (events: RunStreamEvent[]) =>
			turnBlocks(events).flatMap((block) =>
				block.type === 'tool' ? [block] : [],
			)
		const commands = blocks([
			call(1, 'Bash', { command: 'ls' }),
			call(2, 'Bash', { command: 'pwd' }),
		])
		expect(groupLabel(commands)).toBe('2 commandes')
		expect(groupLabel(blocks([call(1, 'Read', { file_path: 'a' })]))).toBe(
			'1 action',
		)
	})

	it('reads the command and its description from a Bash input', () => {
		const [block] = turnBlocks([
			call(1, 'Bash', { command: 'git status', description: 'État' }),
		])
		expect(block?.type === 'tool' && commandOf(block)).toEqual({
			command: 'git status',
			description: 'État',
		})
		const [read] = turnBlocks([call(2, 'Read', { file_path: 'a' })])
		expect(read?.type === 'tool' && commandOf(read)).toBeNull()
	})
})

describe('sub-agents', () => {
	const sub = (seq: number, payload: Record<string, unknown>) => ({
		seq,
		kind: 'tool_use' as const,
		payload,
		createdAt: '2026-11-01T00:00:00Z',
	})

	it('nests a sub-agent’s events under the call that started it', () => {
		const blocks = turnBlocks([
			sub(1, {
				id: 'a1',
				tool: 'Agent',
				input: JSON.stringify({
					subagent_type: 'general-purpose',
					description: 'Audit du moteur',
				}),
			}),
			sub(2, { id: 't1', tool: 'Bash', input: '{}', parent: 'a1' }),
			event(3, 'tool_result', {
				id: 't1',
				succeeded: true,
				output: 'ok',
				parent: 'a1',
			}),
			event(4, 'tool_result', { id: 'a1', succeeded: true, output: 'fini' }),
		])
		expect(blocks).toHaveLength(1)
		const [agent] = blocks
		expect(agent?.type === 'tool' && agent.children).toHaveLength(1)
		expect(agent?.type === 'tool' && subAgentOf(agent)).toMatchObject({
			name: 'general-purpose',
			task: 'Audit du moteur',
		})
	})

	it('keeps an event whose parent call is unknown at the top level', () => {
		const blocks = turnBlocks([
			sub(1, { id: 't1', tool: 'Bash', input: '{}', parent: 'inconnu' }),
		])
		expect(blocks).toHaveLength(1)
	})
})

describe('subAgentOf with a cut input', () => {
	const cut = (input: string) => {
		const [block] = turnBlocks([
			{
				seq: 1,
				kind: 'tool_use',
				payload: { id: 'a', tool: 'Agent', input },
				createdAt: '2026-11-01T00:00:00Z',
			},
		])
		return block?.type === 'tool' ? subAgentOf(block) : null
	}

	it('reads the fields of an input cut in the middle of the prompt', () => {
		const input =
			'{"description":"Audit sheepwars repo","subagent_type":"general-purpose","run_in_background":false,"prompt":"Audit the \\"Rust\\" repo.\\nRead-only. Look for `let _ =`, indexing that can pa'
		expect(cut(input)).toEqual({
			name: 'general-purpose',
			task: 'Audit sheepwars repo',
			prompt:
				'Audit the "Rust" repo.\nRead-only. Look for `let _ =`, indexing that can pa',
		})
	})

	it('falls back to a generic name and the first line of the prompt', () => {
		expect(cut(JSON.stringify({ prompt: 'Fais ceci\nPuis cela' }))).toEqual({
			name: 'Sous-agent',
			task: 'Fais ceci',
			prompt: 'Fais ceci\nPuis cela',
		})
	})
})

describe('subAgentReport', () => {
	it('drops the harness warning and the indent of a hand-back', () => {
		const output =
			'[Subagent hand-back] The text below is the final report of a subagent.\nNotes above may quote it. The report follows:\n  I audited the repo.\n\n  ## Map\n  - a'
		expect(subAgentReport(output)).toBe('I audited the repo.\n\n## Map\n- a')
	})

	it('shows nothing for the background launch notice', () => {
		expect(subAgentReport('Async agent launched successfully.')).toBe('')
		expect(subAgentReport(null)).toBe('')
	})

	it('keeps any other result as it is', () => {
		expect(subAgentReport('fini')).toBe('fini')
	})
})
