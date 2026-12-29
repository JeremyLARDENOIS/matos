import { describe, expect, it } from 'vitest'
import { chatErrorMessage, streamErrorMessage } from '#/domain/chat/chat-errors'
import { ApiRequestError } from '#/lib/api-error'

describe('chatErrorMessage', () => {
	it.each([
		[409, 'turn_in_progress', /répond déjà/],
		[409, 'conversation_full', /limite/],
		[409, 'captain_not_configured', /Paramètres › Modèles/],
		[409, 'captain_needs_api_key', /jeton Claude Code/],
		[409, 'captain_account_unusable', /Choisis-en un autre/],
		[409, 'captain_unavailable', /FerrisKey/],
		[422, 'validation', /vide, trop long/],
		[404, 'not_found', /introuvable/],
	])('explains %s %s', (status, code, expected) => {
		expect(chatErrorMessage(new ApiRequestError(status, code, 'x'))).toMatch(
			expected,
		)
	})
})

describe('streamErrorMessage', () => {
	it.each([
		['provider_error', /quota/],
		['budget_spent', /budget/],
		['turn_timeout', /trop de temps/],
		['storage_failed', /enregistrée/],
	])('maps %s', (code, expected) => {
		expect(streamErrorMessage(code, 'quota')).toMatch(expected)
	})

	it.each([
		['rate_limited', /trop de demandes/],
		['overloaded', /surchargé/],
		['unauthorized', /refusé la clé/],
		['upstream', /en panne/],
	])('says what a provider answering %s means', (reason, expected) => {
		expect(
			streamErrorMessage('provider_error', `unavailable: ${reason}`),
		).toMatch(expected)
	})
})
