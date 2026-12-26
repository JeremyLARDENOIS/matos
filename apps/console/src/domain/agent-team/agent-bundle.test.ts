import { describe, expect, it } from 'vitest'
import {
	bundleFileName,
	bundleText,
	readBundle,
} from '#/domain/agent-team/agent-bundle'
import { agentBundle } from '#/test-utils/agent-bundle'

const read = (file: unknown) => readBundle(JSON.stringify(file))

describe('agent files', () => {
	it('reads back what an export wrote', () => {
		const bundle = agentBundle()
		expect(readBundle(bundleText(bundle))).toEqual({ ok: true, bundle })
		expect(bundleFileName(bundle)).toBe('agent-leads.json')
	})

	it('accepts a file that leaves out what is optional', () => {
		expect(
			read({
				format: 'matos.agent',
				version: 1,
				agent: { slug: 'a', name: 'A' },
			}).ok,
		).toBe(true)
	})

	it.each([
		['text', 'bonjour'],
		['another json', '{"nodes": []}'],
		['a list', '[]'],
		['null', 'null'],
	])('refuses %s as not being an agent', (_, text) => {
		expect(readBundle(text)).toEqual({
			ok: false,
			error: "Ce fichier n'est pas un agent exporté depuis Matos.",
		})
	})

	it('names the version as the problem', () => {
		const result = read({ ...agentBundle(), version: 2 })
		expect(result.ok ? '' : result.error).toMatch(/autre version/)
	})

	it.each([
		['no agent', { agent: undefined }],
		['a name that is no text', { agent: { slug: 'a', name: 3 } }],
		[
			'settings that are a list',
			{ agent: { slug: 'a', name: 'A', settings: [] } },
		],
		['skills without a slug', { skills: [{ name: 'x' }] }],
		['skills that are no list', { skills: {} }],
		['connectors that are no text', { connectors: [1] }],
	])('refuses a damaged file: %s', (_, change) => {
		const result = read({ ...agentBundle(), ...change })
		expect(result.ok ? '' : result.error).toMatch(/incomplet ou abîmé/)
	})
})
