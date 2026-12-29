import { screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { renderAtPath } from '#/components/layout/test-router'
import { AgentWizardDialog } from '#/domain/agent-team/feature/agent-wizard-dialog'
import { skill } from '#/domain/skills/test-fixtures'
import { clearAuth } from '#/store/auth.store'
import { TEMPLATES } from '#/test-utils/agent-templates'
import { mockApi, withQueryClient } from '#/test-utils/api-mock'
import { chooseValue, listValues } from '#/test-utils/combobox'
import { HARNESS_ROUTES } from '#/test-utils/harnesses'
import { pickOption } from '#/test-utils/select'
import { TEAM, teamAgent } from '#/test-utils/team-agents'

const EXTRA = ['/agents', '/agents/nouveau', '/agents/$agentId/{-$tab}']

const click = async (
	user: ReturnType<typeof userEvent.setup>,
	name: string | RegExp,
) => user.click(await screen.findByRole('button', { name }))

async function nameIt(user: ReturnType<typeof userEvent.setup>, name: string) {
	await user.type(await screen.findByLabelText("Nom de l'agent"), name)
	await click(user, 'Continuer →')
}

const mount = (props: Parameters<typeof AgentWizardDialog>[0] = {}) =>
	renderAtPath(
		withQueryClient(<AgentWizardDialog {...props} />),
		'/agents/nouveau',
		EXTRA,
	)

const CONNECTORS = {
	...HARNESS_ROUTES,
	'GET /api/v1/skills': {
		items: [skill('humanizer'), skill('gitlab-mr')],
	},
	'GET /api/v1/mcp-connectors': {
		items: [
			{
				id: 'c-1',
				slug: 'chatwoot',
				name: 'Chatwoot',
				url: 'https://chat.example.com/mcp',
				issuer: 'https://chat.example.com',
				resource: 'https://chat.example.com/mcp',
				scopes: [],
				connected: true,
				archived: false,
				created_by: 'u',
				created_at: '2026-11-01T00:00:00Z',
				updated_at: '2026-11-01T00:00:00Z',
			},
		],
	},
}

function calls(fetchMock: ReturnType<typeof mockApi>, method: string) {
	return fetchMock.mock.calls
		.filter(([, init]) => init?.method === method)
		.map(([url, init]) => ({
			path: new URL(String(url)).pathname,
			body: JSON.parse(String(init?.body)),
		}))
}

const agentPosts = (fetchMock: ReturnType<typeof mockApi>) =>
	calls(fetchMock, 'POST').filter((c) => c.path === '/api/v1/team/agents')

describe('agent wizard', () => {
	afterEach(() => {
		vi.unstubAllGlobals()
		clearAuth()
	})

	it('creates a fully configured agent from scratch', async () => {
		const user = userEvent.setup()
		const created = teamAgent('a-darnold', 'Darnold', { slug: 'darnold' })
		const fetchMock = mockApi({
			...CONNECTORS,
			'GET /api/v1/team/agents': { items: TEAM },
			'POST /api/v1/team/agents': { status: 201, body: created },
			'PATCH /api/v1/team/agents/a-darnold': { ...created, revision: 2 },
		})
		const { router } = await mount()
		await nameIt(user, 'Darnold')
		await click(user, 'From scratch')

		const model = await screen.findByRole('button', {
			name: /^Modèle : GPT-6 Sol/,
		})
		expect(await listValues(user, model)).toEqual([
			'key-openai|gpt-6-sol',
			'key-openai|gpt-6-mini',
		])
		await chooseValue(user, model, 'key-openai|gpt-6-mini')
		await user.keyboard('{Escape}')
		await user.type(screen.getByLabelText('Titre'), 'Relais')
		await pickOption(screen.getByLabelText('Rapporte à'), 'a-chief')
		await user.click(await screen.findByRole('checkbox', { name: 'Chatwoot' }))
		await chooseValue(user, screen.getByLabelText('Compétences'), 'humanizer')
		await click(user, "Créer l'agent")

		await waitFor(() => expect(calls(fetchMock, 'PATCH')).toHaveLength(1))
		const [post] = agentPosts(fetchMock)
		expect(post?.body).toMatchObject({
			slug: 'darnold',
			name: 'Darnold',
			description: 'Relais',
			reports_to: 'a-chief',
			connector_grants: ['chatwoot'],
			model: 'gpt-6-mini',
		})
		const [configured] = calls(fetchMock, 'PATCH')
		expect(configured?.path).toBe('/api/v1/team/agents/a-darnold')
		expect(configured?.body.config).toMatchObject({
			adapter: 'Codex',
			providerKey: 'key-openai',
			title: 'Relais',
		})
		expect(configured?.body.skills).toEqual(['humanizer'])
		expect(configured?.body.change_summary).toBe('configuration initiale')
		await waitFor(() =>
			expect(router.state.location.pathname).toBe('/agents/a-darnold'),
		)
	}, 40000)

	it('creates the agent even when no provider is connected', async () => {
		const user = userEvent.setup()
		const fetchMock = mockApi({
			...CONNECTORS,
			'GET /api/v1/me/providers': { providers: [] },
			'GET /api/v1/team/agents': { items: [] },
			'POST /api/v1/team/agents': {
				status: 201,
				body: teamAgent('a-zoe', 'Zoé'),
			},
		})
		await mount()
		await nameIt(user, 'Zoé')
		await click(user, 'From scratch')
		expect(await screen.findByText(/Aucun fournisseur connecté/)).toBeTruthy()
		await click(user, "Créer l'agent")
		await waitFor(() => expect(agentPosts(fetchMock)).toHaveLength(1))
		expect(agentPosts(fetchMock)[0]?.body).toMatchObject({
			slug: 'zoe',
			model: '',
			connector_grants: [],
			reports_to: null,
		})
	})

	it('derives a free slug from the name', async () => {
		const user = userEvent.setup()
		const fetchMock = mockApi({
			...CONNECTORS,
			'GET /api/v1/team/agents': {
				items: [teamAgent('a-dev', 'Dev', { slug: 'dev' })],
			},
			'POST /api/v1/team/agents': {
				status: 201,
				body: teamAgent('a-dev-2', 'Dev'),
			},
		})
		await mount()
		await nameIt(user, 'Dev')
		await click(user, 'From scratch')
		await user.click(screen.getByLabelText('Rapporte à'))
		await screen.findByRole('option', { name: 'Dev' })
		await user.keyboard('{Escape}')
		await click(user, "Créer l'agent")
		await waitFor(() => expect(agentPosts(fetchMock)).toHaveLength(1))
		expect(agentPosts(fetchMock)[0]?.body.slug).toBe('dev-2')
	})

	it('explains a duplicate name and stays on the wizard', async () => {
		const user = userEvent.setup()
		mockApi({
			...CONNECTORS,
			'GET /api/v1/team/agents': { items: [] },
			'POST /api/v1/team/agents': {
				status: 409,
				body: { code: 'conflict', message: 'dup', status: 409 },
			},
		})
		await mount()
		await nameIt(user, 'Dev')
		await click(user, 'From scratch')
		await click(user, "Créer l'agent")
		expect(await screen.findByText('Un agent porte déjà ce nom.')).toBeTruthy()
		expect(screen.getByRole('button', { name: "Créer l'agent" })).toBeTruthy()
	})

	it('opens on the name field and closes on the list', async () => {
		const user = userEvent.setup()
		mockApi({ ...CONNECTORS, 'GET /api/v1/team/agents': { items: [] } })
		const { router } = await mount({ filter: 'pause' })
		await screen.findByRole('dialog', { name: 'Nouvel agent' })
		await waitFor(() =>
			expect(document.activeElement).toBe(
				screen.getByLabelText("Nom de l'agent"),
			),
		)
		await click(user, 'Annuler')
		await waitFor(() => expect(router.state.location.pathname).toBe('/agents'))
		expect(router.state.location.search).toEqual({ filtre: 'pause' })
	})

	it('asks before dropping an agent already named', async () => {
		const user = userEvent.setup()
		mockApi({ ...CONNECTORS, 'GET /api/v1/team/agents': { items: [] } })
		const { router } = await mount()
		await nameIt(user, 'Zoé')
		await user.keyboard('{Escape}')
		await screen.findByRole('alertdialog', { name: 'Abandonner la création ?' })
		await click(user, 'Continuer à modifier')
		expect(router.state.location.pathname).toBe('/agents/nouveau')
		await user.keyboard('{Escape}')
		await click(user, 'Abandonner')
		await waitFor(() => expect(router.state.location.pathname).toBe('/agents'))
	})

	it('goes back and keeps the answers', async () => {
		const user = userEvent.setup()
		mockApi({ ...CONNECTORS, 'GET /api/v1/team/agents': { items: [] } })
		await mount()
		await nameIt(user, 'Zoé')
		await click(user, 'From scratch')
		await user.type(screen.getByLabelText('Titre'), 'Relais')
		await click(user, '← Retour')
		await click(user, '← Retour')
		expect(
			(screen.getByLabelText("Nom de l'agent") as HTMLInputElement).value,
		).toBe('Zoé')
		await click(user, 'Continuer →')
		await click(user, 'From scratch')
		expect((screen.getByLabelText('Titre') as HTMLInputElement).value).toBe(
			'Relais',
		)
	})

	const TEMPLATE_ROUTES = {
		...CONNECTORS,
		'GET /api/v1/skills': { items: [skill('gherkin'), skill('humanizer')] },
		'GET /api/v1/team/agent-templates': TEMPLATES,
		'GET /api/v1/team/agents': { items: TEAM },
		'POST /api/v1/team/agents': {
			status: 201,
			body: teamAgent('a-verif', 'Vérif'),
		},
		'PATCH /api/v1/team/agents/a-verif': teamAgent('a-verif', 'Vérif'),
	}

	it('creates the agent from a template under the chosen name, without any grant', async () => {
		const user = userEvent.setup()
		const fetchMock = mockApi(TEMPLATE_ROUTES)
		await mount()
		await nameIt(user, 'Vérif')
		await click(user, 'Utiliser un template')
		await click(user, 'Audit des tests')
		await click(user, "Créer l'agent")

		await waitFor(() => expect(calls(fetchMock, 'PATCH')).toHaveLength(1))
		const [post] = agentPosts(fetchMock)
		expect(post?.body).toMatchObject({
			slug: 'verif',
			name: 'Vérif',
			role: 'Ingénieur',
			description: 'Repère les tests manquants.',
			model: 'claude-sonnet-5-5',
			hue: 150,
			instructions: "Tu es l'agent d'audit des tests de l'équipe.",
			connector_grants: [],
		})
		expect(post?.body).not.toHaveProperty('repository_grants')
		expect(calls(fetchMock, 'PATCH')[0]?.body.skills).toEqual(['gherkin'])
	}, 40000)

	it('opens on the template a link points to', async () => {
		const user = userEvent.setup()
		mockApi(TEMPLATE_ROUTES)
		await mount({ templateSlug: 'securite' })
		await nameIt(user, 'Garde')
		expect(
			(await screen.findByRole('button', { name: 'Sécurité' })).getAttribute(
				'aria-pressed',
			),
		).toBe('true')
	})

	it('waits for a choice when the linked template does not exist', async () => {
		const user = userEvent.setup()
		const fetchMock = mockApi(TEMPLATE_ROUTES)
		await mount({ templateSlug: 'inconnu' })
		await nameIt(user, 'Garde')
		await screen.findByRole('button', { name: 'Sécurité' })
		const create = screen.getByRole('button', { name: "Créer l'agent" })
		expect((create as HTMLButtonElement).disabled).toBe(true)
		expect(agentPosts(fetchMock)).toEqual([])
	})
})
