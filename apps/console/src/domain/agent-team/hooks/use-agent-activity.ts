import { useQuery } from '@tanstack/react-query'
import { useMemo } from 'react'
import { tanstackApi } from '#/api'
import { activityByAgent, activityWindow } from '#/domain/agent-team/team-card'
import { useAccessToken } from '#/domain/identity/hooks/use-access-token'

/** Exécutions et coût de chaque agent sur les 14 derniers jours. */
export function useAgentActivity() {
	const accessToken = useAccessToken()
	const window = useMemo(() => activityWindow(new Date()), [])
	const query = useQuery({
		...tanstackApi.get('/api/v1/analytics/costs/agents', { query: window })
			.queryOptions,
		enabled: Boolean(accessToken),
		retry: false,
	})
	const rows = query.data?.rows
	const byAgent = useMemo(() => (rows ? activityByAgent(rows) : null), [rows])
	if (byAgent) return byAgent
	return query.isError ? 'unavailable' : 'loading'
}
