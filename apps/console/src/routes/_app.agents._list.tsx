import { createFileRoute, Outlet } from '@tanstack/react-router'
import {
	type AgentFilter,
	parseAgentFilter,
} from '#/domain/agent-team/agent-filters'
import { AgentTeamPage } from '#/domain/agent-team/feature/agent-team-page'

export const Route = createFileRoute('/_app/agents/_list')({
	validateSearch: (
		search: Record<string, unknown>,
	): { filtre?: AgentFilter } => {
		const filtre = parseAgentFilter(search.filtre)
		return filtre === 'tous' ? {} : { filtre }
	},
	component: AgentsRoute,
})

function AgentsRoute() {
	const { filtre } = Route.useSearch()
	return (
		<>
			<AgentTeamPage filter={filtre} />
			<Outlet />
		</>
	)
}
