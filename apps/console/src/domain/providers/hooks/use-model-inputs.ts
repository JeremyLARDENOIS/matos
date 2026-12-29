import { useMemo } from 'react'
import { useModelCatalog } from '#/domain/providers/hooks/use-model-assignments'
import { type InputsOf, modelInputs } from '#/domain/providers/model-inputs'

const CATALOG_FRESH_MS = 5 * 60_000

export function useModelInputs(): InputsOf {
	const models = useModelCatalog(true, CATALOG_FRESH_MS).data?.models
	return useMemo(() => modelInputs(models ?? []), [models])
}
