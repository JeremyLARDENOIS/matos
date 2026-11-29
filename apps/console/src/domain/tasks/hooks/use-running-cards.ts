import { useMemo } from 'react'
import { useActiveRuns } from '#/domain/dashboard/hooks/use-dashboard-data'

/** Les tâches dont un run est en cours : elles affichent un loader. */
export function useRunningCardIds(): ReadonlySet<string> {
	const items = useActiveRuns().data?.items
	return useMemo(
		() =>
			new Set(
				(items ?? []).flatMap((run) =>
					run.run.card_id ? [run.run.card_id] : [],
				),
			),
		[items],
	)
}
