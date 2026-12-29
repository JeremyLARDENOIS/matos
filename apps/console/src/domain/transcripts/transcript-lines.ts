export interface TranscriptLine {
	voice: string | null
	text: string
}

export interface VoiceSample {
	quote: string
	turns: number
}

type LabelOf = (voice: string) => string

const SEPARATOR = ' : '
const TELLING_LENGTH = 40

export function plainLines(text: string): TranscriptLine[] {
	return text
		.replace(/\r\n?/g, '\n')
		.split('\n')
		.map((line) => ({ voice: null, text: line }))
}

export function turnLines(
	turns: ReadonlyArray<{ speaker: string; text: string }>,
): TranscriptLine[] {
	return turns.map((turn) => ({
		voice: turn.speaker,
		text: turn.text.replace(/\s+/g, ' ').trim(),
	}))
}

export function voicesOf(lines: readonly TranscriptLine[]): string[] {
	return [...new Set(lines.flatMap((line) => (line.voice ? [line.voice] : [])))]
}

function renderLine(line: TranscriptLine, labelOf: LabelOf): string {
	return line.voice === null
		? line.text
		: `${labelOf(line.voice)}${SEPARATOR}${line.text}`
}

export function renderLines(
	lines: readonly TranscriptLine[],
	labelOf: LabelOf,
): string {
	return lines.map((line) => renderLine(line, labelOf)).join('\n')
}

function parseLine(
	raw: string,
	voices: readonly string[],
	labelOf: LabelOf,
): TranscriptLine {
	for (const voice of voices) {
		const prefix = `${labelOf(voice)}${SEPARATOR}`
		if (raw.startsWith(prefix)) {
			return { voice, text: raw.slice(prefix.length) }
		}
	}
	return { voice: null, text: raw }
}

export function editLines(
	lines: readonly TranscriptLine[],
	edited: string,
	labelOf: LabelOf,
): TranscriptLine[] {
	const before = lines.map((line) => renderLine(line, labelOf))
	const after = edited.split('\n')
	const shortest = Math.min(before.length, after.length)
	let head = 0
	while (head < shortest && before[head] === after[head]) head += 1
	let tail = 0
	while (
		tail < shortest - head &&
		before[before.length - 1 - tail] === after[after.length - 1 - tail]
	) {
		tail += 1
	}
	const voices = voicesOf(lines)
	const changed = after.slice(head, after.length - tail).map((raw, index) => {
		const previous = lines[head + index]?.voice
		return parseLine(raw, previous ? [previous, ...voices] : voices, labelOf)
	})
	return [
		...lines.slice(0, head),
		...changed,
		...lines.slice(lines.length - tail),
	]
}

export function sampleOf(
	lines: readonly TranscriptLine[],
	voice: string,
): VoiceSample {
	const spoken = lines.filter((line) => line.voice === voice)
	const longest = spoken.reduce(
		(best, line) => (line.text.length > best.length ? line.text : best),
		'',
	)
	const telling = spoken.find((line) => line.text.length >= TELLING_LENGTH)
	return { quote: telling?.text ?? longest, turns: spoken.length }
}
