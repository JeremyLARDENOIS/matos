import type { Schemas } from '#/api/api.client'
import { type Money, moneyToUsd, USD_MONEY, usdToMoney } from '#/lib/format'

const MICROS_PER_USD = 1_000_000
const MAX_MICROS = 1_000_000_000_000

export interface PriceDraft {
	input: string
	output: string
}

export type PriceRequestResult =
	| { ok: true; request: Schemas.UpdateModelPriceRequest }
	| { ok: false; reason: string }

const shown = (micros: number | null | undefined, money: Money): string =>
	micros === null || micros === undefined
		? ''
		: String(
				Math.round(usdToMoney(micros / MICROS_PER_USD, money) * 10_000) /
					10_000,
			)

export function priceDraftOf(
	model: Schemas.ModelResponse,
	money: Money = USD_MONEY,
): PriceDraft {
	return {
		input: shown(model.price?.input_per_mtok_micros, money),
		output: shown(model.price?.output_per_mtok_micros, money),
	}
}

function microsOf(value: string, money: Money): number | null {
	const amount = Number(value.replace(',', '.').trim())
	if (!value.trim() || !Number.isFinite(amount) || amount < 0) return null
	const micros = Math.round(moneyToUsd(amount, money) * MICROS_PER_USD)
	return micros <= MAX_MICROS ? micros : null
}

export function priceRequestOf(
	model: Schemas.ModelResponse,
	draft: PriceDraft,
	money: Money = USD_MONEY,
): PriceRequestResult {
	const input = microsOf(draft.input, money)
	const output = microsOf(draft.output, money)
	if (input === null || output === null)
		return {
			ok: false,
			reason: `Prix invalide pour ${model.id} : deux montants positifs, par million de jetons.`,
		}
	return {
		ok: true,
		request: {
			provider: model.provider,
			model: model.id,
			input_per_mtok_micros: input,
			output_per_mtok_micros: output,
		},
	}
}

export function describePriceError(error: unknown): string {
	const status = (error as { status?: number } | null)?.status
	if (status === 403)
		return 'Seuls les administrateurs de Matos peuvent changer un prix.'
	if (status === 422)
		return 'Prix refusé par le serveur : vérifie les montants.'
	return "Le prix n'a pas pu être enregistré."
}

export const pricedModels = (
	models: ReadonlyArray<Schemas.ModelResponse>,
): Schemas.ModelResponse[] => models.filter((model) => model.capabilities.chat)
