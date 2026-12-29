import type { LucideIcon } from 'lucide-react'
import {
	Box,
	Building2,
	Captions,
	ChartColumn,
	CircleCheck,
	Cpu,
	Folder,
	GitBranch,
	HardHat,
	History,
	House,
	Inbox,
	MessageSquare,
	Plug,
	Radio,
	Repeat,
	Server,
	Settings,
	Shield,
	Sparkles,
	Users,
} from 'lucide-react'

export interface NavItem {
	to:
		| '/'
		| '/inbox/{-$tab}'
		| '/chat'
		| '/transcripts/nouveau'
		| '/tasks'
		| '/clients'
		| '/projects'
		| '/worksites'
		| '/routines'
		| '/artifacts'
		| '/agents'
		| '/runners'
		| '/skills'
		| '/sources'
		| '/connectors/{-$tab}'
		| '/settings/integrations/github'
		| '/settings/organization'
		| '/settings/providers'
		| '/approvals'
		| '/audit/{-$tab}'
		| '/metrics/{-$tab}'
		| '/providers'
	label: string
	icon: LucideIcon
	live?: boolean
}

export interface NavSection {
	/** Titre de la section ; vide pour le groupe du haut, sans titre. */
	label: string
	items: ReadonlyArray<NavItem>
}

export const NAV_SECTIONS: ReadonlyArray<NavSection> = [
	{
		label: '',
		items: [
			{ to: '/', label: 'Tableau de bord', icon: House, live: true },
			{ to: '/inbox/{-$tab}', label: 'Boîte de réception', icon: Inbox },
		],
	},
	{
		label: 'Travailler',
		items: [
			{ to: '/chat', label: 'Conversations', icon: MessageSquare },
			{ to: '/transcripts/nouveau', label: 'Transcripts', icon: Captions },
			{ to: '/tasks', label: 'Tâches', icon: CircleCheck },
			{ to: '/clients', label: 'Clients', icon: Building2 },
			{ to: '/projects', label: 'Projets', icon: Folder },
			{ to: '/worksites', label: 'Chantiers', icon: HardHat },
			{ to: '/routines', label: 'Routines', icon: Repeat },
			{ to: '/artifacts', label: 'Artifacts', icon: Box },
		],
	},
	{
		label: 'Équipe',
		items: [
			{ to: '/agents', label: 'Agents', icon: Users },
			{ to: '/runners', label: 'Runners', icon: Server },
			{ to: '/skills', label: 'Compétences', icon: Sparkles },
			{ to: '/settings/providers', label: 'Modèles', icon: Cpu },
		],
	},
	{
		label: 'Contexte',
		items: [
			{ to: '/sources', label: 'Sources', icon: Radio },
			{ to: '/connectors/{-$tab}', label: 'Connecteurs', icon: Plug },
			{ to: '/settings/integrations/github', label: 'GitHub', icon: GitBranch },
		],
	},
	{
		label: 'Contrôler',
		items: [
			{ to: '/approvals', label: 'Approbations', icon: Shield },
			{ to: '/audit/{-$tab}', label: 'Audit', icon: History },
			{ to: '/metrics/{-$tab}', label: 'Métriques', icon: ChartColumn },
			{ to: '/settings/organization', label: 'Réglages', icon: Settings },
		],
	},
]

/** Compteurs ambres : un humain doit agir (Amber Rule). */
export const ATTENTION_DESTINATIONS: ReadonlySet<NavItem['to']> = new Set([
	'/tasks',
	'/inbox/{-$tab}',
	'/approvals',
])
