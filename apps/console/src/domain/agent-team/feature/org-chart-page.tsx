import { InlineAlert } from '#/components/layout/inline-alert'
import { Page } from '#/components/layout/page'
import { Skeleton } from '#/components/ui/skeleton'
import { parseConfig } from '#/domain/agent-team/agent-config'
import { ImportAgent } from '#/domain/agent-team/feature/import-agent'
import { useTeamAgents } from '#/domain/agent-team/hooks/use-team-agents'
import { buildOrgTree } from '#/domain/agent-team/org-tree'
import { AgentsEmpty } from '#/domain/agent-team/ui/agents-empty'
import {
	AgentsHeader,
	HEADER_ACTION,
} from '#/domain/agent-team/ui/agents-header'
import { AgentsTabs } from '#/domain/agent-team/ui/agents-tabs'
import {
	type OrgEntry,
	OrgTreeView,
} from '#/domain/agent-team/ui/org-tree-view'
import { Panel } from '#/domain/agent-team/ui/panel'

export function OrgChartPage() {
	const query = useTeamAgents(false)
	const agents = query.data?.items ?? []
	const entries = buildOrgTree(agents).flatMap((node): OrgEntry[] => {
		const agent = agents.find((a) => a.id === node.id)
		if (!agent) return []
		return [
			{
				agent,
				depth: node.depth,
				subCount: node.subCount,
				canDelegate: parseConfig(agent).canDeleg,
			},
		]
	})
	return (
		<Page>
			<AgentsHeader
				orgChart
				importAction={<ImportAgent className={HEADER_ACTION} />}
			/>
			<AgentsTabs />
			{query.isSuccess && entries.length === 0 ? (
				<AgentsEmpty filter="tous" />
			) : (
				<Panel>
					{query.isError ? (
						<InlineAlert tone="danger">
							Impossible de charger l'organigramme.
						</InlineAlert>
					) : query.isPending ? (
						<output className="grid gap-2 p-3">
							<span className="sr-only">Chargement…</span>
							<Skeleton className="h-9" />
							<Skeleton className="h-9" />
						</output>
					) : (
						<OrgTreeView entries={entries} />
					)}
				</Panel>
			)}
		</Page>
	)
}
