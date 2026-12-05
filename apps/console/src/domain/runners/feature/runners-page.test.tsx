import { screen, within } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import type { Schemas } from '#/api/api.client'
import { renderAtPath } from '#/components/layout/test-router'
import { RunnersPage } from '#/domain/runners/feature/runners-page'
import { clearAuth } from '#/store/auth.store'
import { mockApi, withQueryClient } from '#/test-utils/api-mock'

const POSTE: Schemas.RunnerResponse = {
	id: 'poste',
	name: 'Poste de Jérémy',
	labels: ['local'],
	harnesses: [
		{ cli: 'claude', version: '2.1.0', signed_in: true },
		{ cli: 'codex', version: '0.64.0', signed_in: false },
	],
	heartbeat_secs: 30,
	last_seen_at: new Date().toISOString(),
	online: true,
}

const VM: Schemas.RunnerResponse = {
	id: 'vm2',
	name: 'VM de test',
	labels: [],
	harnesses: [],
	heartbeat_secs: 30,
	last_seen_at: '2026-11-01T00:00:00Z',
	online: false,
}

async function open(routes: Parameters<typeof mockApi>[0]) {
	mockApi(routes)
	await renderAtPath(withQueryClient(<RunnersPage />), '/runners')
}

afterEach(() => {
	vi.unstubAllGlobals()
	clearAuth()
})

describe('RunnersPage', () => {
	it('lists the runners with their state and their CLIs', async () => {
		await open({ 'GET /api/v1/runners': { items: [POSTE, VM] } })
		const poste = (await screen.findByText('Poste de Jérémy')).closest('tr')
		if (!poste) throw new Error('no row')
		expect(within(poste).getByText('En ligne')).toBeTruthy()
		expect(within(poste).getByText('poste · local')).toBeTruthy()
		expect(within(poste).getByText('Claude Code')).toBeTruthy()
		expect(within(poste).getByText('2.1.0')).toBeTruthy()
		expect(within(poste).getByText('· connecté')).toBeTruthy()
		expect(within(poste).getByText('Codex')).toBeTruthy()
		expect(within(poste).getByText('· non connecté')).toBeTruthy()
		const vm = screen.getByText('VM de test').closest('tr')
		if (!vm) throw new Error('no row')
		expect(within(vm).getByText('Hors ligne')).toBeTruthy()
		expect(within(vm).getByText('Aucun CLI annoncé')).toBeTruthy()
		expect(screen.getByText(/1 en ligne sur 2/)).toBeTruthy()
	})

	it('explains how to start a runner when there is none', async () => {
		await open({ 'GET /api/v1/runners': { items: [] } })
		expect(await screen.findByText('Aucun runner')).toBeTruthy()
		expect(screen.getByText('RUNNER_ID=mon-poste matos-runner')).toBeTruthy()
	})

	it('shows a load error', async () => {
		await open({
			'GET /api/v1/runners': {
				status: 500,
				body: { code: 'internal', message: 'x', status: 500 },
			},
		})
		expect(
			await screen.findByText('Impossible de charger les runners.'),
		).toBeTruthy()
	})
})
