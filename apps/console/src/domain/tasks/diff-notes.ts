import type { Schemas } from '#/api/api.client'
import type { DiffLine } from '#/domain/tasks/checkpoints'

export type DiffSide = Schemas.DiffNoteSideDto

/** Une ligne d'un fichier, d'un côté du diff. */
export interface LineTarget {
	path: string
	side: DiffSide
	line: number
}

export interface NumberedLine extends DiffLine {
	/** Sa place dans le patch. */
	position: number
	/** Null pour les en-têtes : on ne peut pas y poser de note. */
	target: LineTarget | null
}

/** Les lignes `start..end` choisies, `anchor` étant celle du premier clic. */
export interface LineSelection {
	path: string
	side: DiffSide
	anchor: number
	start: number
	end: number
}

type Anchored = Pick<
	Schemas.DiffNoteResponse,
	'path' | 'start_line' | 'end_line' | 'side'
>

const HUNK = /^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@/

function stripPrefix(path: string, prefix: string): string {
	return path.startsWith(prefix) ? path.slice(prefix.length) : path
}

/** Numérote chaque ligne d'un patch unifié dans son fichier, côté ancien ou nouveau. */
export function numberPatch(lines: ReadonlyArray<DiffLine>): NumberedLine[] {
	let oldPath = ''
	let newPath = ''
	let oldLine = 0
	let newLine = 0
	const path = () =>
		newPath === '' || newPath === '/dev/null' ? oldPath : newPath
	return lines.map((line, position) => {
		const { text } = line
		if (line.kind === 'meta') {
			if (text.startsWith('diff ')) {
				oldPath = ''
				newPath = ''
			} else if (text.startsWith('--- ')) {
				oldPath = stripPrefix(text.slice(4), 'a/')
			} else if (text.startsWith('+++ ')) {
				newPath = stripPrefix(text.slice(4), 'b/')
			}
			return { ...line, position, target: null }
		}
		if (line.kind === 'hunk') {
			const match = HUNK.exec(text)
			if (match) {
				oldLine = Number(match[1])
				newLine = Number(match[2])
			}
			return { ...line, position, target: null }
		}
		if (text.startsWith('\\') || path() === '') {
			return { ...line, position, target: null }
		}
		if (line.kind === 'remove') {
			const target = { path: path(), side: 'old' as const, line: oldLine }
			oldLine += 1
			return { ...line, position, target }
		}
		const target = { path: path(), side: 'new' as const, line: newLine }
		if (line.kind === 'context') oldLine += 1
		newLine += 1
		return { ...line, position, target }
	})
}

/** Un clic choisit une ligne (ou la relâche) ; un clic avec Maj étend depuis la première. */
export function extendSelection(
	current: LineSelection | null,
	target: LineTarget,
	extend: boolean,
): LineSelection | null {
	const sameLane =
		current !== null &&
		current.path === target.path &&
		current.side === target.side
	if (extend && sameLane) {
		return {
			...current,
			start: Math.min(current.anchor, target.line),
			end: Math.max(current.anchor, target.line),
		}
	}
	if (
		sameLane &&
		current.start === target.line &&
		current.end === target.line
	) {
		return null
	}
	return {
		path: target.path,
		side: target.side,
		anchor: target.line,
		start: target.line,
		end: target.line,
	}
}

export function inSelection(
	selection: LineSelection | null,
	target: LineTarget,
): boolean {
	return (
		selection !== null &&
		selection.path === target.path &&
		selection.side === target.side &&
		target.line >= selection.start &&
		target.line <= selection.end
	)
}

const SIDE_LABEL: Record<DiffSide, string> = {
	new: 'côté nouveau',
	old: 'côté ancien',
}

/** « src/a.ts lignes 10-12 (côté nouveau) », comme dans le message envoyé à l'agent. */
export function anchorLabel(note: Anchored): string {
	const lines =
		note.start_line === note.end_line
			? `ligne ${note.start_line}`
			: `lignes ${note.start_line}-${note.end_line}`
	return `${note.path} ${lines} (${SIDE_LABEL[note.side]})`
}

/**
 * Les notes encore ouvertes (brouillons et envoyées) qui finissent sur cette
 * ligne : on les affiche sous elle, dans tous les diffs du fichier.
 */
export function notesEndingAt<
	T extends Anchored & { status: Schemas.DiffNoteStatusDto },
>(notes: ReadonlyArray<T>, target: LineTarget): T[] {
	return notes.filter(
		(note) =>
			note.status !== 'resolved' &&
			note.path === target.path &&
			note.side === target.side &&
			note.end_line === target.line,
	)
}

export function sendLabel(count: number): string {
	return `Envoyer ${count} ${count > 1 ? 'notes' : 'note'} à l'agent`
}
