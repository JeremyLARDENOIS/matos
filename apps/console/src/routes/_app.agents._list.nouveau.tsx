import { createFileRoute, retainSearchParams } from '@tanstack/react-router'
import type { AgentFilter } from '#/domain/agent-team/agent-filters'
import { AgentWizardDialog } from '#/domain/agent-team/feature/agent-wizard-dialog'

interface WizardSearch {
	gabarit?: string
	filtre?: AgentFilter
}

export const Route = createFileRoute('/_app/agents/_list/nouveau')({
	validateSearch: (search: Record<string, unknown>): WizardSearch =>
		typeof search.gabarit === 'string' && search.gabarit
			? { gabarit: search.gabarit }
			: {},
	search: { middlewares: [retainSearchParams<WizardSearch>(['filtre'])] },
	component: AgentWizardRoute,
})

function AgentWizardRoute() {
	const { gabarit, filtre } = Route.useSearch()
	return <AgentWizardDialog templateSlug={gabarit} filter={filtre} />
}
