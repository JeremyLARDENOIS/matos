import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { renderAtPath } from '#/components/layout/test-router'
import { ApprovalsPage } from '#/domain/approvals/feature/approvals-page'
import { approval } from '#/domain/approvals/test-fixtures'
import { clearAuth } from '#/store/auth.store'
import { mockApi, withQueryClient } from '#/test-utils/api-mock'
import { DEV, TEAM } from '#/test-utils/team-agents'

const EXTRA = ['/tasks', '/tasks/$taskId']
const CARD = 'C0FFEE00-0000-4000-8000-000000000001'
const hoursAgo = (hours: number) =>
	new Date(Date.now() - hours * 3_600_000).toISOString()

const SEND = approval('ap-1', {
	title: 'Envoyer le devis',
	requested_by_agent_id: DEV.id,
	card_id: CARD,
	detail: {
		tool: 'gmail.send',
		arguments: { to: 'client@example.com', subject: 'Devis' },
	},
})

type Routes = Parameters<typeof mockApi>[0]

async function open(routes: Routes = {}) {
	const fetchMock = mockApi({
		'GET /api/v1/approvals': { items: [SEND], pending: 1 },
		'GET /api/v1/team/agents': { items: TEAM },
		'GET /api/v1/approval-envelopes': { items: [] },
		...routes,
	})
	await renderAtPath(withQueryClient(<ApprovalsPage />), '/approvals', EXTRA)
	return fetchMock
}

function calls(fetchMock: ReturnType<typeof mockApi>, method: string) {
	return fetchMock.mock.calls
		.filter(([, init]) => init?.method === method)
		.map(([url, init]) => ({
			url: new URL(String(url)),
			body: init?.body ? JSON.parse(String(init.body)) : undefined,
		}))
}

afterEach(() => {
	vi.unstubAllGlobals()
	clearAuth()
})

describe('ApprovalsPage', () => {
	it('renders a tool call with its tool, arguments, agent and task', async () => {
		await open()
		expect(
			screen.getByRole('heading', { name: 'Approbations', level: 1 }),
		).toBeTruthy()
		const card = await screen.findByRole('article', {
			name: 'Envoyer le devis',
		})
		expect(within(card).getByText('gmail.send')).toBeTruthy()
		expect(within(card).getByLabelText('Arguments').textContent).toContain(
			'"subject": "Devis"',
		)
		expect(within(card).getByText(/Dev demande/)).toBeTruthy()
		expect(within(card).getByText(/Tâche C0FFEE00/)).toBeTruthy()
		const link = within(card).getByRole('link', {
			name: 'Voir la tâche : Envoyer le devis',
		})
		expect(link.getAttribute('href')).toBe(`/tasks/${CARD.toLowerCase()}`)
		expect(screen.queryByText(/démonstration/i)).toBeNull()
	})

	it('shows a plan and applies it', async () => {
		const user = userEvent.setup()
		const PLAN = approval('ap-9', {
			kind: 'repository_change',
			title: 'Plan de Dev à appliquer sur Hypolia/lobby',
			requested_by_agent_id: DEV.id,
			card_id: CARD,
			detail: {
				repository: 'Hypolia/lobby',
				base_branch: 'main',
				plan: '## Menu\n\n- Retirer **Pitchout**',
				truncated: false,
			},
		})
		const fetchMock = await open({
			'GET /api/v1/approvals': { items: [PLAN], pending: 1 },
			'POST /api/v1/approvals/ap-9/decide': {
				...PLAN,
				status: 'approved',
				resumed_run_id: 'run-3',
				resume_error: null,
			},
		})
		const card = await screen.findByRole('article', { name: PLAN.title })
		expect(
			within(card).getByText('Plan à appliquer', { exact: false }),
		).toBeTruthy()
		expect(within(card).getByText('Hypolia/lobby')).toBeTruthy()
		const plan = within(card).getByLabelText('Plan')
		expect(within(plan).getByRole('heading', { name: 'Menu' })).toBeTruthy()
		expect(within(plan).getByText('Pitchout').tagName).toBe('STRONG')
		await user.click(
			within(card).getByRole('button', { name: `Appliquer : ${PLAN.title}` }),
		)
		expect(await screen.findByText(/Plan appliqué/)).toBeTruthy()
		expect(calls(fetchMock, 'POST')[0]).toMatchObject({
			body: { decision: 'approve' },
		})
	})

	it('shows the empty state', async () => {
		await open({ 'GET /api/v1/approvals': { items: [], pending: 0 } })
		expect(
			await screen.findByText('Aucune approbation en attente'),
		).toBeTruthy()
	})

	it('lists the decisions of the last 7 days from the unfiltered list', async () => {
		const fetchMock = await open({
			'GET /api/v1/approvals': {
				items: [
					SEND,
					approval('ap-2', {
						title: 'Écrire dans le Drive',
						status: 'approved',
						decided_by: 'Camille',
						decided_at: hoursAgo(3),
					}),
					approval('ap-3', {
						title: 'Vieille décision',
						status: 'rejected',
						decided_by: 'Camille',
						decided_at: hoursAgo(24 * 10),
					}),
				],
				pending: 1,
			},
		})
		const list = await screen.findByRole('list', {
			name: 'Approbations décidées',
		})
		expect(within(list).getByText('Écrire dans le Drive')).toBeTruthy()
		expect(within(list).getByText('Approuvée')).toBeTruthy()
		expect(within(list).queryByText('Vieille décision')).toBeNull()
		expect(within(list).queryByText('Envoyer le devis')).toBeNull()
		expect(
			calls(fetchMock, 'GET').some(
				(c) =>
					c.url.pathname === '/api/v1/approvals' &&
					!c.url.searchParams.has('status'),
			),
		).toBe(true)
		expect(
			screen.getAllByRole('article').map((a) => a.getAttribute('aria-label')),
		).toEqual(['Envoyer le devis'])
	})

	it('says when nothing was decided lately', async () => {
		await open()
		expect(
			await screen.findByText('Aucune décision ces 7 derniers jours'),
		).toBeTruthy()
	})

	it('approves with a note and links the resumed run to its task', async () => {
		const user = userEvent.setup()
		const fetchMock = await open({
			'POST /api/v1/approvals/ap-1/decide': {
				...SEND,
				status: 'approved',
				resumed_run_id: 'run-2',
				resume_error: null,
			},
		})
		await screen.findByRole('article')
		await user.type(screen.getByLabelText('Note (optionnelle)'), 'OK pour moi')
		await user.click(
			screen.getByRole('button', { name: 'Approuver : Envoyer le devis' }),
		)
		expect(await screen.findByText(/Exécution relancée/)).toBeTruthy()
		const link = screen.getByRole('link', { name: 'Voir la tâche' })
		expect(link.getAttribute('href')).toBe(`/tasks/${CARD.toLowerCase()}`)
		expect(calls(fetchMock, 'POST')[0]).toMatchObject({
			body: { decision: 'approve', note: 'OK pour moi' },
		})
	})

	it('says why an approved call did not start a new run', async () => {
		const user = userEvent.setup()
		await open({
			'POST /api/v1/approvals/ap-1/decide': {
				...SEND,
				status: 'approved',
				resumed_run_id: null,
				resume_error:
					'the assigned agent is paused: resume it before running it',
			},
		})
		await user.click(
			await screen.findByRole('button', {
				name: 'Approuver : Envoyer le devis',
			}),
		)
		expect(
			await screen.findByText(
				/n'a pas été relancée : the assigned agent is paused/,
			),
		).toBeTruthy()
		expect(screen.getByRole('link', { name: 'Voir la tâche' })).toBeTruthy()
	})

	it('rejects without a note', async () => {
		const user = userEvent.setup()
		const fetchMock = await open({
			'POST /api/v1/approvals/ap-1/decide': {
				...SEND,
				status: 'rejected',
				resume_error: null,
			},
		})
		await user.click(
			await screen.findByRole('button', {
				name: 'Refuser : Envoyer le devis',
			}),
		)
		expect(
			await screen.findByText(
				/Demande refusée. Le refus est noté sur la tâche./,
			),
		).toBeTruthy()
		expect(calls(fetchMock, 'POST')[0]?.body).toEqual({ decision: 'reject' })
	})

	it('explains a 409 when the approval is no longer pending', async () => {
		const user = userEvent.setup()
		await open({
			'POST /api/v1/approvals/ap-1/decide': {
				status: 409,
				body: { code: 'conflict', message: 'not pending', status: 409 },
			},
		})
		await user.click(
			await screen.findByRole('button', {
				name: 'Approuver : Envoyer le devis',
			}),
		)
		expect((await screen.findByRole('alert')).textContent).toMatch(
			/n'est plus en attente/,
		)
	})

	it('shows the decision of a decided approval when its row opens', async () => {
		const user = userEvent.setup()
		await open({
			'GET /api/v1/approvals': {
				items: [
					approval('ap-2', {
						title: 'Écrire dans le Drive',
						kind: 'agent_action',
						detail: { path: 'compta/' },
						status: 'rejected',
						decided_by: 'Baptiste',
						decided_at: hoursAgo(2),
						decision_note: 'Pas maintenant',
					}),
				],
				pending: 0,
			},
		})
		const list = await screen.findByRole('list', {
			name: 'Approbations décidées',
		})
		const row = within(list).getByText('Écrire dans le Drive')
		const details = row.closest('details') as HTMLDetailsElement
		expect(details.open).toBe(false)
		await user.click(row)
		expect(details.open).toBe(true)
		expect(within(details).getByText(/Refusée par Baptiste/)).toBeTruthy()
		expect(within(details).getByText('« Pas maintenant »')).toBeTruthy()
		expect(within(details).getByLabelText('Détail').textContent).toContain(
			'compta/',
		)
		expect(
			within(details).queryByRole('button', { name: /Approuver/ }),
		).toBeNull()
		expect(screen.queryByRole('article')).toBeNull()
		expect(screen.getByText('Aucune approbation en attente')).toBeTruthy()
	})
})

const ENVELOPE = {
	id: 'env-1',
	agent_id: DEV.id,
	member_id: 'm-1',
	tools: ['gmail.send'],
	max_calls: 5,
	used_calls: 2,
	status: 'active',
	expires_at: '2099-01-01T10:00:00Z',
	created_by: 'm-1',
	created_at: '2026-11-18T09:00:00Z',
	revoked_at: null,
	revoked_by: null,
}

describe('ApprovalsPage effect and expiry', () => {
	it('shows what approving does and when the request expires', async () => {
		await open({
			'GET /api/v1/approval-envelopes': { items: [] },
			'GET /api/v1/approvals': {
				items: [
					approval('ap-1', { title: 'Relancer', on_approve: 'resume_run' }),
					approval('ap-2', { title: 'Plan', on_approve: 'apply_plan' }),
					approval('ap-3', { title: 'Note', on_approve: 'record_only' }),
				],
				pending: 3,
			},
		})
		const resume = await screen.findByRole('article', { name: 'Relancer' })
		expect(within(resume).getByText(/le run reprend/)).toBeTruthy()
		expect(within(resume).getByText(/Si tu approuves/)).toBeTruthy()
		expect(within(resume).getByText(/Expire le/)).toBeTruthy()
		expect(
			within(screen.getByRole('article', { name: 'Plan' })).getByText(
				/applique le plan sur une branche/,
			),
		).toBeTruthy()
		expect(
			within(screen.getByRole('article', { name: 'Note' })).getByText(
				/la décision est seulement enregistrée/,
			),
		).toBeTruthy()
	})

	it('counts down the expiry of a pending request', async () => {
		await open({
			'GET /api/v1/approvals': {
				items: [
					approval('ap-1', {
						title: 'Bientôt',
						expires_at: new Date(Date.now() + 47 * 60_000).toISOString(),
					}),
				],
				pending: 1,
			},
		})
		const card = await screen.findByRole('article', { name: 'Bientôt' })
		expect(within(card).getByText(/Expire dans (46|47) min/)).toBeTruthy()
	})

	it('moves a lapsed request to the decisions, without decision buttons', async () => {
		await open({
			'GET /api/v1/approvals': {
				items: [
					approval('ap-1', { title: 'Trop tard', expires_at: hoursAgo(1) }),
				],
				pending: 1,
			},
		})
		const list = await screen.findByRole('list', {
			name: 'Approbations décidées',
		})
		expect(within(list).getByText('Trop tard')).toBeTruthy()
		expect(within(list).getByText('Expirée')).toBeTruthy()
		expect(within(list).getByText('Personne')).toBeTruthy()
		expect(screen.queryByRole('article')).toBeNull()
		expect(screen.queryByRole('button', { name: /Approuver/ })).toBeNull()
	})

	it('explains a 409 on decide', async () => {
		const user = userEvent.setup()
		await open({
			'POST /api/v1/approvals/ap-1/decide': {
				status: 409,
				body: { code: 'conflict', message: 'expired', status: 409 },
			},
		})
		await user.click(
			await screen.findByRole('button', {
				name: 'Approuver : Envoyer le devis',
			}),
		)
		expect(
			await screen.findByText(/elle a expiré ou a déjà été traitée/),
		).toBeTruthy()
	})
})

describe('ApprovalsPage approve and authorize', () => {
	it('approves then creates an envelope for the agent and tool', async () => {
		const user = userEvent.setup()
		const fetchMock = await open({
			'GET /api/v1/approval-envelopes': { items: [] },
			'POST /api/v1/approvals/ap-1/decide': {
				...SEND,
				status: 'approved',
				resumed_run_id: 'run-2',
				resume_error: null,
			},
			'POST /api/v1/approval-envelopes': { status: 201, body: ENVELOPE },
		})
		await screen.findByRole('article')
		await user.type(screen.getByLabelText('Note (optionnelle)'), 'ok')
		await user.click(
			screen.getByRole('button', {
				name: 'Approuver et autoriser les prochains appels : Envoyer le devis',
			}),
		)
		const dialog = await screen.findByRole('dialog')
		expect(
			(within(dialog).getByLabelText(/Nombre d'appels/) as HTMLInputElement)
				.value,
		).toBe('5')
		await user.clear(within(dialog).getByLabelText(/Nombre d'appels/))
		await user.type(within(dialog).getByLabelText(/Nombre d'appels/), '10')
		await user.click(within(dialog).getByRole('button', { name: '24 h' }))
		await user.click(
			within(dialog).getByRole('button', { name: 'Approuver et autoriser' }),
		)
		expect(await screen.findByText(/Pré-approbation créée/)).toBeTruthy()
		const posts = calls(fetchMock, 'POST')
		expect(posts.map((c) => c.url.pathname)).toEqual([
			'/api/v1/approvals/ap-1/decide',
			'/api/v1/approval-envelopes',
		])
		expect(posts[0]?.body).toEqual({ decision: 'approve', note: 'ok' })
		expect(posts[1]?.body).toEqual({
			agent_id: DEV.id,
			tools: ['gmail.send'],
			max_calls: 10,
			expires_in_minutes: 1440,
		})
	})

	it('hides the action when the agent is unknown', async () => {
		await open({
			'GET /api/v1/approvals': {
				items: [approval('ap-1', { title: 'Sans agent' })],
				pending: 1,
			},
		})
		await screen.findByRole('article', { name: 'Sans agent' })
		expect(
			screen.queryByRole('button', { name: /Approuver et autoriser/ }),
		).toBeNull()
	})

	it('refuses a number of calls above 100', async () => {
		const user = userEvent.setup()
		await open()
		await user.click(
			await screen.findByRole('button', {
				name: /Approuver et autoriser les prochains appels/,
			}),
		)
		const dialog = await screen.findByRole('dialog')
		await user.clear(within(dialog).getByLabelText(/Nombre d'appels/))
		await user.type(within(dialog).getByLabelText(/Nombre d'appels/), '101')
		expect(
			(
				within(dialog).getByRole('button', {
					name: 'Approuver et autoriser',
				}) as HTMLButtonElement
			).disabled,
		).toBe(true)
	})
})

describe('ApprovalsPage pre-approvals', () => {
	it('lists active envelopes and revokes one after confirmation', async () => {
		const user = userEvent.setup()
		const fetchMock = await open({
			'GET /api/v1/approval-envelopes': { items: [ENVELOPE] },
			'DELETE /api/v1/approval-envelopes/env-1': { status: 204, body: null },
		})
		const section = await screen.findByRole('region', {
			name: 'Pré-approbations',
		})
		expect(await within(section).findByText(/gmail\.send/)).toBeTruthy()
		expect(within(section).getByText(/2\/5 appels/)).toBeTruthy()
		await user.click(
			within(section).getByRole('button', {
				name: /Révoquer la pré-approbation/,
			}),
		)
		const dialog = await screen.findByRole('alertdialog')
		expect(calls(fetchMock, 'DELETE')).toHaveLength(0)
		await user.click(within(dialog).getByRole('button', { name: 'Révoquer' }))
		await waitFor(() => expect(calls(fetchMock, 'DELETE')).toHaveLength(1))
		expect(calls(fetchMock, 'DELETE')[0]?.url.pathname).toBe(
			'/api/v1/approval-envelopes/env-1',
		)
	})

	it('asks for inactive envelopes through the toggle', async () => {
		const user = userEvent.setup()
		const fetchMock = await open({
			'GET /api/v1/approval-envelopes': {
				items: [{ ...ENVELOPE, status: 'expired' }],
			},
		})
		const section = await screen.findByRole('region', {
			name: 'Pré-approbations',
		})
		await user.click(within(section).getByLabelText('Afficher les inactives'))
		await waitFor(() =>
			expect(
				calls(fetchMock, 'GET').some(
					(c) =>
						c.url.pathname === '/api/v1/approval-envelopes' &&
						c.url.searchParams.get('include_inactive') === 'true',
				),
			).toBe(true),
		)
		expect(await within(section).findByText('Expirée')).toBeTruthy()
		expect(
			within(section).queryByRole('button', { name: /Révoquer/ }),
		).toBeNull()
	})
})
