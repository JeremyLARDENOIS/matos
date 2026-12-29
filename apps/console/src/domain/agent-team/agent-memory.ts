export interface MemoryLine {
	index: number
	text: string
}

const RUN_AUTHOR = 'agent:'

export function memoryLines(content: string): ReadonlyArray<MemoryLine> {
	return content
		.split('\n')
		.map((text, index) => ({ index, text }))
		.filter((line) => line.text.trim() !== '')
}

export function withoutLine(content: string, index: number): string {
	const lines = content.split('\n')
	if (index < 0 || index >= lines.length) return content
	return [...lines.slice(0, index), ...lines.slice(index + 1)].join('\n')
}

export function memoryAuthor(updatedBy: string): string {
	return updatedBy.startsWith(RUN_AUTHOR) ? 'une exécution' : updatedBy
}

export function describeMemoryError(error: unknown): string {
	const status = (error as { status?: number } | null)?.status
	if (status === 422)
		return 'Mémoire refusée : 8000 caractères au plus, et aucune ligne qui ressemble à un secret.'
	if (status === 403)
		return 'Seuls les administrateurs peuvent modifier la mémoire.'
	if (status === 404) return "Cet agent n'existe plus."
	return "L'enregistrement a échoué. Réessaie."
}
