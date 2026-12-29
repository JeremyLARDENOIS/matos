import { Link } from '@tanstack/react-router'
import { Plus } from 'lucide-react'
import type { ReactNode } from 'react'
import { PageHeader } from '#/components/layout/page-header'
import { Button } from '#/components/ui/button'

interface Props {
	orgChart?: boolean
	importAction: ReactNode
}

export const HEADER_ACTION = 'h-9 rounded-md px-3.5 text-sm squircle'

export function AgentsHeader({ orgChart = false, importAction }: Props) {
	return (
		<PageHeader
			title="Agents"
			description="Ton équipe : qui fait quoi, avec quel modèle, et jusqu'où elle peut aller."
			actions={
				<>
					<Button asChild variant="secondary" className={HEADER_ACTION}>
						<Link
							to="/agents/organigramme"
							aria-current={orgChart ? 'page' : undefined}
						>
							Organigramme
						</Link>
					</Button>
					{importAction}
					<Button asChild className={HEADER_ACTION}>
						<Link to="/agents/nouveau" resetScroll={false}>
							<Plus aria-hidden="true" />
							Recruter un agent
						</Link>
					</Button>
				</>
			}
		/>
	)
}
