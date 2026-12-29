import type { Schemas } from '#/api/api.client'

export type AgentBundle = Schemas.AgentBundleDto

export type ReadBundle =
	{ ok: true; bundle: AgentBundle } | { ok: false; error: string }

export const BUNDLE_MAX_BYTES = 8 * 1024 * 1024

const FORMAT = 'matos.agent'
const VERSION = 1

const NOT_AN_AGENT = "Ce fichier n'est pas un agent exporté depuis Matos."
const DAMAGED = 'Ce fichier est incomplet ou abîmé : exporte à nouveau l’agent.'

type Fields = Readonly<Record<string, unknown>>

const isFields = (value: unknown): value is Fields =>
	typeof value === 'object' && value !== null && !Array.isArray(value)

const hasTexts = (
	fields: Fields,
	required: ReadonlyArray<string>,
	optional: ReadonlyArray<string>,
) =>
	required.every((key) => typeof fields[key] === 'string') &&
	optional.every(
		(key) => fields[key] === undefined || typeof fields[key] === 'string',
	)

const isListOf = (value: unknown, accepts: (item: unknown) => boolean) =>
	value === undefined || (Array.isArray(value) && value.every(accepts))

const isText = (value: unknown) => typeof value === 'string'

const isAgent = (value: unknown) =>
	isFields(value) &&
	hasTexts(
		value,
		['slug', 'name'],
		['role', 'description', 'model', 'instructions'],
	) &&
	(value.hue === undefined || typeof value.hue === 'number') &&
	(value.settings === undefined || isFields(value.settings))

const isSkill = (value: unknown) =>
	isFields(value) &&
	hasTexts(value, ['slug', 'name'], ['description', 'content'])

const refused = (error: string): ReadBundle => ({ ok: false, error })

export function readBundle(text: string): ReadBundle {
	let file: unknown
	try {
		file = JSON.parse(text)
	} catch {
		return refused(NOT_AN_AGENT)
	}
	if (!isFields(file) || file.format !== FORMAT) return refused(NOT_AN_AGENT)
	if (file.version !== VERSION)
		return refused(
			'Ce fichier vient d’une autre version de Matos, que celle-ci ne sait pas lire.',
		)
	const complete =
		isAgent(file.agent) &&
		isListOf(file.skills, isSkill) &&
		isListOf(file.connectors, isText) &&
		isListOf(file.repositories, isText)
	return complete
		? { ok: true, bundle: file as unknown as AgentBundle }
		: refused(DAMAGED)
}

export const bundleFileName = (bundle: AgentBundle) =>
	`agent-${bundle.agent.slug}.json`

export const bundleText = (bundle: AgentBundle) =>
	`${JSON.stringify(bundle, null, 2)}\n`

export function describeImportError(error: unknown): string {
	const status = (error as { status?: number } | null)?.status
	if (status === 403)
		return 'Seuls les administrateurs peuvent importer un agent.'
	if (status === 409)
		return 'Un agent ou une compétence du même nom vient d’être ajouté. Réessaie.'
	if (status === 413) return 'Ce fichier est trop lourd : 8 Mo au plus.'
	if (status === 422)
		return 'Import refusé : une information du fichier est invalide.'
	return "L'import a échoué. Réessaie."
}

export function describeExportError(error: unknown): string {
	const status = (error as { status?: number } | null)?.status
	if (status === 403) return "Tu n'as pas le droit d'exporter cet agent."
	if (status === 404) return "Cet agent n'existe plus."
	return "L'export a échoué. Réessaie."
}
