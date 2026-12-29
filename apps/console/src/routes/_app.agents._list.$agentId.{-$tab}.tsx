import { createFileRoute, retainSearchParams } from '@tanstack/react-router'
import type { AgentFilter } from '#/domain/agent-team/agent-filters'
import { AgentDialog } from '#/domain/agent-team/feature/agent-dialog'
import type { InstructionsMode } from '#/domain/agent-team/ui/instructions-tab'

const MODES: ReadonlyArray<InstructionsMode> = ['lire', 'editer', 'brut']

interface AgentSearch {
	mode?: InstructionsMode
	filtre?: AgentFilter
}

export const Route = createFileRoute('/_app/agents/_list/$agentId/{-$tab}')({
	validateSearch: (search: Record<string, unknown>): AgentSearch => {
		const mode = MODES.find((m) => m === search.mode)
		return mode ? { mode } : {}
	},
	search: { middlewares: [retainSearchParams<AgentSearch>(['filtre'])] },
	component: AgentRoute,
})

function AgentRoute() {
	const { agentId, tab } = Route.useParams()
	const { mode, filtre } = Route.useSearch()
	return <AgentDialog agentId={agentId} tab={tab} mode={mode} filter={filtre} />
}
