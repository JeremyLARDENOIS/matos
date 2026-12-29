export interface Crumb {
	label: string
	to?: string
}

export interface EntityNames {
	source: (id: string) => string | undefined
	routine: (id: string) => string | undefined
	artifact: (id: string) => string | undefined
}

const SECTION_LABELS: Readonly<Record<string, string>> = {
	dashboard: 'Tableau de bord',
	inbox: 'Boîte de réception',
	transcripts: 'Transcripts',
	tasks: 'Tâches',
	projects: 'Projets',
	worksites: 'Chantiers',
	routines: 'Routines',
	artifacts: 'Artifacts',
	agents: 'Agents',
	runners: 'Runners',
	skills: 'Compétences',
	sources: 'Sources',
	connectors: 'Connecteurs',
	approvals: 'Approbations',
	audit: 'Audit',
	metrics: 'Métriques',
}

const NEW_LABELS: Readonly<Record<string, string>> = {
	tasks: 'Nouvelle tâche',
	routines: 'Nouvelle routine',
	sources: 'Nouvelle source',
}

const NEW_SEGMENTS: Readonly<Record<string, string>> = {
	tasks: 'nouvelle',
	routines: 'nouvelle',
	sources: 'nouvelle',
}

const HOME = 'Tableau de bord'

const NO_NAMES: EntityNames = {
	source: () => undefined,
	routine: () => undefined,
	artifact: () => undefined,
}

function decode(segment: string): string {
	try {
		return decodeURIComponent(segment)
	} catch {
		return segment
	}
}

/**
 * Fil d'Ariane de la barre du haut, après l'organisation : la page seule pour une
 * section, la section puis le nom de l'objet pour une fiche (source, routine, artifact)
 * ou son identifiant quand l'API ne fournit pas de nom.
 */
export function breadcrumbs(
	pathname: string,
	names: EntityNames = NO_NAMES,
): ReadonlyArray<Crumb> {
	const [section, id] = pathname.split('/').filter(Boolean)
	if (!section) return [{ label: HOME }]
	if (pathname.startsWith('/settings/integrations/github')) {
		return [{ label: 'GitHub' }]
	}
	if (pathname.startsWith('/settings/providers')) {
		return [{ label: 'Clés LLM' }]
	}
	if (pathname.startsWith('/settings/organization')) {
		return [{ label: 'Réglages' }]
	}
	const label = SECTION_LABELS[section] ?? decode(section)
	if (!id) return [{ label }]
	const parent: Crumb = { label, to: `/${section}` }
	if (id === NEW_SEGMENTS[section]) {
		return [parent, { label: NEW_LABELS[section] ?? decode(id) }]
	}
	const raw = decode(id)
	if (section === 'sources') {
		return [parent, { label: names.source(raw) ?? raw }]
	}
	if (section === 'routines') {
		return [parent, { label: names.routine(raw) ?? raw }]
	}
	if (section === 'artifacts') {
		return [parent, { label: names.artifact(raw) ?? raw.slice(0, 8) }]
	}
	return [{ label }]
}
