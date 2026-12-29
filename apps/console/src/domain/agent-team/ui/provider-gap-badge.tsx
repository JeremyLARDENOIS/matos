import { Link } from '@tanstack/react-router'
import { TriangleAlert } from 'lucide-react'
import { badgeVariants } from '#/components/ui/badge'
import { cn } from '#/lib/utils'

interface Props {
	agentId: string
	className?: string
}

export function ProviderGapBadge({ agentId, className }: Props) {
	return (
		<Link
			to="/agents/$agentId/{-$tab}"
			resetScroll={false}
			params={{ agentId, tab: 'runtime' }}
			title="Choisir le fournisseur et le modèle"
			className={cn(
				badgeVariants({ variant: 'attention' }),
				'tracking-normal hover:underline focus-visible:outline-2 focus-visible:outline-ring',
				className,
			)}
		>
			<TriangleAlert aria-hidden="true" className="size-3.5" />
			Fournisseur LLM manquant
		</Link>
	)
}
