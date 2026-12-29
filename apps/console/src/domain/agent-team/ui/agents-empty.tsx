import { Link } from '@tanstack/react-router'
import {
	Archive,
	CirclePause,
	Loader,
	type LucideIcon,
	Plus,
	TriangleAlert,
	Users,
} from 'lucide-react'
import { EmptyState } from '#/components/layout/empty-state'
import { Button } from '#/components/ui/button'
import type { AgentFilter } from '#/domain/agent-team/agent-filters'

interface Props {
	filter: AgentFilter
}

const COPY: Readonly<
	Record<AgentFilter, { icon: LucideIcon; title: string; description: string }>
> = {
	tous: {
		icon: Users,
		title: 'Aucun agent',
		description:
			'Recrute ton premier agent : rôle, modèle, dépôts, permissions.',
	},
	actifs: {
		icon: Loader,
		title: 'Aucun agent au travail',
		description: "Un agent apparaît ici pendant qu'il exécute une tâche.",
	},
	pause: {
		icon: CirclePause,
		title: 'Aucun agent en pause',
		description: 'Les agents que tu mets en pause apparaissent ici.',
	},
	erreur: {
		icon: TriangleAlert,
		title: 'Aucun agent en erreur',
		description: 'Les agents en erreur apparaissent ici.',
	},
	archives: {
		icon: Archive,
		title: 'Aucun agent archivé',
		description: 'Les agents que tu archives apparaissent ici.',
	},
}

export function AgentsEmpty({ filter }: Props) {
	return (
		<EmptyState
			{...COPY[filter]}
			action={
				filter === 'tous' ? (
					<Button asChild>
						<Link to="/agents/nouveau" resetScroll={false}>
							<Plus aria-hidden="true" />
							Recruter un premier agent
						</Link>
					</Button>
				) : undefined
			}
		/>
	)
}
