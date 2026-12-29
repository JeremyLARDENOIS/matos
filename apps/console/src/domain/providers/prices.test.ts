import { describe, expect, it } from 'vitest'
import type { Schemas } from '#/api/api.client'
import {
	describePriceError,
	priceDraftOf,
	pricedModels,
	priceRequestOf,
} from '#/domain/providers/prices'

const model = (
	extra: Partial<Schemas.ModelResponse> = {},
): Schemas.ModelResponse => ({
	id: 'claude-haiku-5-5',
	provider: 'anthropic',
	key_ids: [],
	display_name: 'Haiku',
	capabilities: {
		chat: true,
		embeddings: false,
		ocr: false,
		transcription: false,
		image_input: false,
		pdf_input: false,
	},
	price: {
		custom: false,
		input_per_mtok_micros: 1_000_000,
		output_per_mtok_micros: 5_000_000,
	},
	...extra,
})

describe('model prices', () => {
	it('shows the stored price per million tokens in the organization currency', () => {
		expect(priceDraftOf(model())).toEqual({ input: '1', output: '5' })
		expect(priceDraftOf(model(), { currency: 'EUR', rate: 0.9 })).toEqual({
			input: '0.9',
			output: '4.5',
		})
		expect(priceDraftOf(model({ price: null }))).toEqual({
			input: '',
			output: '',
		})
	})

	it('builds the request in USD micros whatever the currency entered', () => {
		expect(priceRequestOf(model(), { input: '1,5', output: '7' })).toEqual({
			ok: true,
			request: {
				provider: 'anthropic',
				model: 'claude-haiku-5-5',
				input_per_mtok_micros: 1_500_000,
				output_per_mtok_micros: 7_000_000,
			},
		})
		const eur = priceRequestOf(
			model(),
			{ input: '0,9', output: '4,5' },
			{ currency: 'EUR', rate: 0.9 },
		)
		expect(eur.ok && eur.request.input_per_mtok_micros).toBe(1_000_000)
		expect(eur.ok && eur.request.output_per_mtok_micros).toBe(5_000_000)
	})

	it('refuses an empty, negative or absurd amount', () => {
		for (const draft of [
			{ input: '', output: '1' },
			{ input: '1', output: 'abc' },
			{ input: '-1', output: '1' },
			{ input: '2000000', output: '1' },
		]) {
			expect(priceRequestOf(model(), draft).ok).toBe(false)
		}
	})

	it('lists the chat models only and explains the errors', () => {
		const embeddings = model({
			id: 'bge-m3',
			capabilities: {
				chat: false,
				embeddings: true,
				ocr: false,
				transcription: false,
				image_input: false,
				pdf_input: false,
			},
		})
		expect(pricedModels([model(), embeddings]).map((m) => m.id)).toEqual([
			'claude-haiku-5-5',
		])
		expect(describePriceError({ status: 403 })).toContain('administrateurs')
		expect(describePriceError({ status: 422 })).toContain('vérifie')
		expect(describePriceError(new Error('x'))).toContain("n'a pas pu")
	})
})
