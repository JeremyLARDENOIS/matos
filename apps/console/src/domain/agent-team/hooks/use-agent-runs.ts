import { useQuery } from '@tanstack/react-query'
import { api } from '#/api'
import type { Schemas } from '#/api/api.client'
import { useAccessToken } from '#/domain/identity/hooks/use-access-token'

const RUNS_PATH = '/api/v1/runs'
const PAGE_SIZE = 100
const MAX_PAGES = 10

export interface AgentRuns {
	runs: ReadonlyArray<Schemas.RunResponse>
	complete: boolean
}

async function runsSince(
	agentId: string,
	since: string,
	signal: AbortSignal,
): Promise<AgentRuns> {
	const runs: Schemas.RunResponse[] = []
	for (let page = 0; page < MAX_PAGES; page += 1) {
		const { items } = await api.get(RUNS_PATH, {
			query: {
				agent_id: agentId,
				limit: PAGE_SIZE,
				offset: page * PAGE_SIZE,
			},
			overrides: { signal },
		})
		runs.push(...items)
		const oldest = items.at(-1)
		if (
			items.length < PAGE_SIZE ||
			!oldest ||
			Date.parse(oldest.created_at) < Date.parse(since)
		)
			return { runs, complete: true }
	}
	return { runs, complete: false }
}

export function useAgentRuns(agentId: string, since: string) {
	const accessToken = useAccessToken()
	return useQuery({
		queryKey: [{ _id: RUNS_PATH, query: { agent_id: agentId, since } }],
		queryFn: ({ signal }) => runsSince(agentId, since, signal),
		enabled: Boolean(accessToken),
	})
}
