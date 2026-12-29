import { useHarnesses } from '#/domain/agent-team/hooks/use-harnesses'
import { useKeySources } from '#/domain/providers/hooks/use-key-sources'
import { type ModelGroup, runModelGroups } from '#/domain/tasks/run-model'

export function useRunModels(): ReadonlyArray<ModelGroup> {
	const harnesses = useHarnesses().data?.harnesses ?? []
	return runModelGroups(harnesses, useKeySources())
}
