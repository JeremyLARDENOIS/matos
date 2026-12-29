import { useState } from 'react'
import type { Schemas } from '#/api/api.client'
import { useMoney } from '#/domain/organization/hooks/use-money'
import { useModelCatalog } from '#/domain/providers/hooks/use-model-assignments'
import { usePutModelPrice } from '#/domain/providers/hooks/use-model-prices'
import {
	describePriceError,
	type PriceDraft,
	pricedModels,
	priceRequestOf,
} from '#/domain/providers/prices'
import { ModelPrices } from '#/domain/providers/ui/model-prices'

interface Props {
	canManage: boolean
}

export function ModelPricesSection({ canManage }: Props) {
	const catalog = useModelCatalog(canManage)
	const put = usePutModelPrice()
	const money = useMoney()
	const [saveError, setSaveError] = useState<string | null>(null)

	const save = (
		model: Schemas.ModelResponse,
		draft: PriceDraft,
		done: () => void,
	): string | null => {
		const result = priceRequestOf(model, draft, money)
		if (!result.ok) return result.reason
		setSaveError(null)
		put.mutate(
			{ body: result.request },
			{
				onSuccess: done,
				onError: (error) => setSaveError(describePriceError(error)),
			},
		)
		return null
	}

	return (
		<ModelPrices
			models={pricedModels(catalog.data?.models ?? [])}
			money={money}
			canManage={canManage}
			loading={catalog.isPending}
			error={catalog.isError}
			saving={put.isPending}
			saveError={saveError}
			onSave={save}
			onRetry={() => void catalog.refetch()}
		/>
	)
}
