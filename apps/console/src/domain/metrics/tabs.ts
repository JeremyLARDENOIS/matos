export const METRICS_TABS = [
	{ slug: 'projets', label: 'Projets', subject: 'Projet' },
	{ slug: 'agents', label: 'Agents', subject: 'Agent' },
	{ slug: 'modeles', label: 'Modèles', subject: 'Modèle' },
	{ slug: 'utilisateurs', label: 'Utilisateurs', subject: 'Personne' },
] as const

export type MetricsTab = (typeof METRICS_TABS)[number]['slug']

export const DEFAULT_METRICS_TAB: MetricsTab = 'projets'

export function parseMetricsTab(value: string | undefined): MetricsTab {
	return (
		METRICS_TABS.find((tab) => tab.slug === value)?.slug ?? DEFAULT_METRICS_TAB
	)
}

export function tabSubject(tab: MetricsTab): string {
	return METRICS_TABS.find((item) => item.slug === tab)?.subject ?? ''
}
