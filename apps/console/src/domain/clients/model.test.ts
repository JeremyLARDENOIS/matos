import { describe, expect, it } from 'vitest'
import type { Schemas } from '#/api/api.client'
import {
	addAlias,
	createBody,
	draftOf,
	updateBody,
	validateDraft,
} from '#/domain/clients/model'

const client: Schemas.ClientResponse = {
	id: 'c1',
	name: 'Acme',
	aliases: ['ACME SA'],
	notes: 'VIP',
	archived: false,
	created_by: 'u',
	created_at: '2026-11-01T00:00:00Z',
	updated_at: '2026-11-01T00:00:00Z',
}

describe('client model', () => {
	it('builds the create body with trimmed values', () => {
		expect(
			createBody({ name: ' Acme ', aliases: [' a ', ''], notes: ' n ' }),
		).toEqual({ name: 'Acme', aliases: ['a'], notes: 'n' })
	})

	it('sends only the changed fields', () => {
		expect(updateBody(client, draftOf(client))).toEqual({})
		expect(updateBody(client, { ...draftOf(client), notes: 'Autre' })).toEqual({
			notes: 'Autre',
		})
		expect(
			updateBody(client, { ...draftOf(client), aliases: ['ACME SA', 'X'] }),
		).toEqual({ aliases: ['ACME SA', 'X'] })
	})

	it('validates the limits', () => {
		expect(validateDraft({ name: ' ', aliases: [], notes: '' })).toBeTruthy()
		expect(
			validateDraft({ name: 'a'.repeat(121), aliases: [], notes: '' }),
		).toBeTruthy()
		expect(
			validateDraft({ name: 'a', aliases: ['b'.repeat(121)], notes: '' }),
		).toBeTruthy()
		expect(
			validateDraft({ name: 'a', aliases: [], notes: 'n'.repeat(5001) }),
		).toBeTruthy()
		expect(validateDraft({ name: 'a', aliases: ['b'], notes: '' })).toBeNull()
	})

	it('ignores blank and duplicate aliases', () => {
		expect(addAlias(['A'], ' ')).toEqual(['A'])
		expect(addAlias(['A'], 'a')).toEqual(['A'])
		expect(addAlias(['A'], ' B ')).toEqual(['A', 'B'])
	})
})
