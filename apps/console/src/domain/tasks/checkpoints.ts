export type DiffLineKind = 'add' | 'remove' | 'hunk' | 'meta' | 'context'

export interface DiffLine {
	kind: DiffLineKind
	text: string
}

export function parsePatch(patch: string): DiffLine[] {
	if (patch === '') return []
	return patch
		.replace(/\n$/, '')
		.split('\n')
		.map((text) => ({ kind: lineKind(text), text }))
}

function lineKind(text: string): DiffLineKind {
	if (
		text.startsWith('+++') ||
		text.startsWith('---') ||
		text.startsWith('diff ') ||
		text.startsWith('index ')
	) {
		return 'meta'
	}
	if (text.startsWith('@@')) return 'hunk'
	if (text.startsWith('+')) return 'add'
	if (text.startsWith('-')) return 'remove'
	return 'context'
}

export function stepLabel(step: {
	seq: number
	tool: string
	insertions: number
	deletions: number
	files: ReadonlyArray<string>
}): string {
	const count = step.files.length
	const files = `${count} ${count > 1 ? 'fichiers' : 'fichier'}`
	return `Étape ${step.seq} · ${step.tool} · +${step.insertions} −${step.deletions} · ${files}`
}
