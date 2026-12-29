import { modelLabel } from '#/domain/agent-team/model-choice'
import type { ToolView } from '#/domain/chat/chat-state'
import type { MessageFile } from '#/domain/tasks/hooks/use-attachment-drafts'
import { formatDurationTrimmed } from '#/lib/format'

const FOUND = /^(\d+) cartes? trouvées?$/

function searchHeadline(tool: ToolView): string {
	if (tool.status === 'running') return 'Cherche des cartes…'
	const found = FOUND.exec(tool.summary ?? '')
	if (found) {
		const count = Number(found[1])
		return `A cherché ${count} ${count > 1 ? 'cartes' : 'carte'}`
	}
	return tool.summary === 'aucune carte'
		? 'A cherché : aucune carte'
		: 'A cherché des cartes'
}

export const READ_DOCUMENT = 'read_document'

const READ =
	/^(.+), (?:(\d+) page\(s\)|(\d+ voix|voix non séparées)), partie (\d+)\/(\d+), (?:lu|transcrit) par (.+)$/
const UNREAD = /^(.+?\.(?:pdf|mp3|m4a|mp4|wav|webm|ogg|aac)) : (.+)$/i

export interface DocumentRead {
	name: string
	detail: string
}

/** Le fichier qu'un appel a lu : son rang dans la discussion, sinon son nom. */
export function fileOf(
	tool: ToolView,
	files: ReadonlyArray<MessageFile>,
): MessageFile | undefined {
	if (tool.status === 'running') return undefined
	const { name } = documentRead(tool)
	const rank = Number(/"document"\s*:\s*(\d+)/.exec(tool.arguments)?.[1])
	const ranked = files[rank - 1]
	return ranked?.name === name
		? ranked
		: files.find((file) => file.name === name)
}

function readingTime(ms: number | undefined): string | undefined {
	if (ms === undefined || ms < 50) return undefined
	if (ms >= 10_000) return formatDurationTrimmed(ms)
	return `${(ms / 1000).toLocaleString('fr-FR', { maximumFractionDigits: 1 })} s`
}

export function documentRead(tool: ToolView): DocumentRead {
	const summary = tool.summary ?? ''
	if (tool.status === 'running')
		return { name: 'Lecture du document…', detail: '' }
	if (tool.status === 'failed') {
		const [, name = 'Document', reason = summary] = UNREAD.exec(summary) ?? []
		return { name, detail: reason ? `Non lu : ${reason}` : 'Non lu' }
	}
	const [, name, pages, voices, part, parts, model] = READ.exec(summary) ?? []
	if (!name || !model) return { name: 'Document lu', detail: summary }
	const plural = Number(pages) > 1 ? 's' : ''
	const count = voices ?? `${pages} page${plural}`
	const whole = voices ?? `${count} lue${plural}`
	return {
		name,
		detail: [
			Number(parts) > 1 ? `Partie ${part} sur ${parts} · ${count}` : whole,
			modelLabel(model),
			readingTime(tool.latencyMs),
		]
			.filter(Boolean)
			.join(' · '),
	}
}

const FIXED: Record<string, { running: string; done: string }> = {
	propose_card: { running: 'Propose une carte…', done: 'A proposé une carte' },
	comment_card: {
		running: 'Commente une carte…',
		done: 'A commenté une carte',
	},
	list_repositories: {
		running: 'Liste les dépôts…',
		done: 'A listé les dépôts',
	},
}

export function toolHeadline(tool: ToolView): string {
	const base =
		tool.name === 'search_cards'
			? searchHeadline(tool)
			: (FIXED[tool.name]?.[tool.status === 'running' ? 'running' : 'done'] ??
				`Outil ${tool.name}`)
	return tool.status === 'failed' ? `${base} (échec)` : base
}
