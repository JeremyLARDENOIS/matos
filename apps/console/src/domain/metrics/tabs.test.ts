import { describe, expect, it } from 'vitest'
import { parseMetricsTab, tabSubject } from '#/domain/metrics/tabs'

describe('parseMetricsTab', () => {
	it('keeps a known tab', () => {
		expect(parseMetricsTab('modeles')).toBe('modeles')
		expect(parseMetricsTab('utilisateurs')).toBe('utilisateurs')
	})

	it('falls back to projets, the removed tasks tab included', () => {
		expect(parseMetricsTab(undefined)).toBe('projets')
		expect(parseMetricsTab('nope')).toBe('projets')
		expect(parseMetricsTab('taches')).toBe('projets')
	})
})

describe('tabSubject', () => {
	it('names what a tab breaks the cost down by', () => {
		expect(tabSubject('modeles')).toBe('Modèle')
		expect(tabSubject('utilisateurs')).toBe('Personne')
	})
})
