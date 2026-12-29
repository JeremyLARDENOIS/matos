import type { Schemas } from '#/api/api.client'

export const NAME_MAX = 120
export const ALIAS_MAX = 120
export const NOTES_MAX = 5000

export interface ClientDraft {
	name: string
	aliases: ReadonlyArray<string>
	notes: string
}

export const EMPTY_DRAFT: ClientDraft = { name: '', aliases: [], notes: '' }

export const COLUMN_LABELS: Readonly<Record<Schemas.ColumnDto, string>> = {
	proposed: 'Proposées',
	todo: 'À faire',
	in_progress: 'En cours',
	done: 'Terminées',
	rejected: 'Refusées',
}

export function draftOf(client: Schemas.ClientResponse): ClientDraft {
	return {
		name: client.name,
		aliases: client.aliases,
		notes: client.notes,
	}
}

function cleanAliases(aliases: ReadonlyArray<string>): string[] {
	return aliases.map((alias) => alias.trim()).filter(Boolean)
}

export function createBody(draft: ClientDraft): Schemas.CreateClientRequest {
	return {
		name: draft.name.trim(),
		aliases: cleanAliases(draft.aliases),
		notes: draft.notes.trim(),
	}
}

function sameList(a: ReadonlyArray<string>, b: ReadonlyArray<string>) {
	return a.length === b.length && a.every((value, index) => value === b[index])
}

export function updateBody(
	client: Schemas.ClientResponse,
	draft: ClientDraft,
): Schemas.UpdateClientRequest {
	const body: Schemas.UpdateClientRequest = {}
	if (draft.name.trim() !== client.name) body.name = draft.name.trim()
	const aliases = cleanAliases(draft.aliases)
	if (!sameList(aliases, client.aliases)) body.aliases = aliases
	if (draft.notes.trim() !== client.notes) body.notes = draft.notes.trim()
	return body
}

export function validateDraft(draft: ClientDraft): string | null {
	const name = draft.name.trim()
	if (!name) return 'Donne un nom au client'
	if ([...name].length > NAME_MAX) {
		return `Le nom est limité à ${NAME_MAX} caractères`
	}
	if (draft.aliases.some((alias) => [...alias.trim()].length > ALIAS_MAX)) {
		return `Chaque alias est limité à ${ALIAS_MAX} caractères`
	}
	if ([...draft.notes.trim()].length > NOTES_MAX) {
		return `Les notes sont limitées à ${NOTES_MAX} caractères`
	}
	return null
}

export function addAlias(
	aliases: ReadonlyArray<string>,
	raw: string,
): ReadonlyArray<string> {
	const alias = raw.trim()
	if (!alias) return aliases
	const known = aliases.some(
		(entry) => entry.toLowerCase() === alias.toLowerCase(),
	)
	return known ? aliases : [...aliases, alias]
}
