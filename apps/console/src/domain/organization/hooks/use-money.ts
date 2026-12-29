import { useMemo } from 'react'
import { useCurrency } from '#/domain/organization/hooks/use-currency'
import { type Money, USD_MONEY } from '#/lib/format'

export function useMoney(): Money {
	const { data } = useCurrency()
	const currency = data?.currency
	const rate = data?.usd_rate
	return useMemo(
		() =>
			currency !== undefined && rate !== undefined && rate > 0
				? { currency, rate }
				: USD_MONEY,
		[currency, rate],
	)
}
