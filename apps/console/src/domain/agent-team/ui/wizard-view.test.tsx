import { screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'
import { renderAtPath } from '#/components/layout/test-router'
import { WizardView } from '#/domain/agent-team/ui/wizard-view'
import { initialWizard, type WizardState } from '#/domain/agent-team/wizard'
import type { RepositoriesState } from '#/domain/integrations/hooks/use-github'
import { TEMPLATES } from '#/test-utils/agent-templates'
import { expectNoAxeViolations } from '#/test-utils/axe'
import { chooseValue } from '#/test-utils/combobox'
import { choiceGroup } from '#/test-utils/harnesses'

type Props = Parameters<typeof WizardView>[0]

const EXTRA = ['/agents', '/providers', '/settings/integrations/github']

const mount = async (
	patch: Partial<WizardState>,
	extra: Partial<Props> = {},
) => {
	const handlers = {
		onChange: vi.fn(),
		onBack: vi.fn(),
		onNext: vi.fn(),
		onCreate: vi.fn(),
		onCancel: vi.fn(),
	}
	const props: Props = {
		state: { ...initialWizard(), name: 'Darnold', ...patch },
		reportsOptions: [{ value: 'iris', label: 'Iris' }],
		connectors: [{ slug: 'notion', name: 'Notion' }],
		connectorsLoading: false,
		repositories: { kind: 'not_connected' } as RepositoriesState,
		templates: TEMPLATES.items,
		templatesStatus: 'success',
		models: [choiceGroup('anthropic', 'Perso', ['claude-sonnet-5-5'])],
		modelsLoading: false,
		skills: [
			{ slug: 'revue', name: 'Revue de code' },
			{ slug: 'redaction', name: 'Rédaction' },
		],
		skillsLoading: false,
		canAdvance: true,
		busy: false,
		...handlers,
		...extra,
	}
	const view = await renderAtPath(<WizardView {...props} />, '/', EXTRA)
	return { ...handlers, ...view }
}

describe('WizardView', () => {
	it('asks for a name first', async () => {
		const user = userEvent.setup()
		const { onChange, onNext } = await mount({ name: '' })
		expect(
			await screen.findByRole('heading', {
				name: 'Rencontre ton prochain agent',
			}),
		).toBeTruthy()
		const input = screen.getByLabelText("Nom de l'agent")
		await user.type(input, 'D')
		expect(onChange).toHaveBeenCalledWith({ name: 'D' })
		await user.type(input, '{Enter}')
		expect(onNext).toHaveBeenCalledTimes(1)
		expect(screen.getByRole('button', { name: 'Annuler' })).toBeTruthy()
		expect(screen.queryByRole('button', { name: '← Retour' })).toBeNull()
	})

	it('stays on the name while it is empty', async () => {
		const user = userEvent.setup()
		const { onNext } = await mount({ name: '' }, { canAdvance: false })
		const next = await screen.findByRole('button', { name: 'Continuer →' })
		expect((next as HTMLButtonElement).disabled).toBe(true)
		await user.type(screen.getByLabelText("Nom de l'agent"), '{Enter}')
		expect(onNext).not.toHaveBeenCalled()
	})

	it('offers a template or a blank start', async () => {
		const user = userEvent.setup()
		const { onChange, onBack } = await mount({ step: 'start' })
		await user.click(
			await screen.findByRole('button', { name: 'Utiliser un template' }),
		)
		expect(onChange).toHaveBeenCalledWith({ step: 'template' })
		await user.click(screen.getByRole('button', { name: 'From scratch' }))
		expect(onChange).toHaveBeenCalledWith({ step: 'config', template: '' })
		await user.click(screen.getByRole('button', { name: '← Retour' }))
		expect(onBack).toHaveBeenCalledTimes(1)
		expect(screen.queryByRole('button', { name: "Créer l'agent" })).toBeNull()
	})

	it('lists the templates and creates from the chosen one', async () => {
		const user = userEvent.setup()
		const { onChange, onCreate } = await mount({
			step: 'template',
			template: 'securite',
		})
		expect(
			(await screen.findByRole('button', { name: 'Sécurité' })).getAttribute(
				'aria-pressed',
			),
		).toBe('true')
		await user.click(screen.getByRole('button', { name: 'Audit des tests' }))
		expect(onChange).toHaveBeenCalledWith({ template: 'audit-tests' })
		await user.click(screen.getByRole('button', { name: "Créer l'agent" }))
		expect(onCreate).toHaveBeenCalledTimes(1)
	})

	it('says when the templates cannot be loaded', async () => {
		await mount({ step: 'template' }, { templatesStatus: 'error' })
		expect((await screen.findByRole('alert')).textContent).toBe(
			'Impossible de charger les templates.',
		)
	})

	it('gives the full configuration from scratch', async () => {
		const user = userEvent.setup()
		const { onChange } = await mount({
			step: 'config',
			model: 'claude-sonnet-5-5',
		})
		expect(
			await screen.findByRole('heading', { name: 'Configure Darnold' }),
		).toBeTruthy()
		for (const label of [
			'Rôle',
			'Titre',
			'Rapporte à',
			/^Modèle :/,
			'Cadence des réveils',
			/Instructions de départ/,
			'Compétences',
		]) {
			expect(screen.getByLabelText(label)).toBeTruthy()
		}
		await user.click(screen.getByLabelText(/^Modèle :/))
		await user.click(
			await screen.findByRole('option', { name: 'Claude Sonnet 5.5' }),
		)
		expect(onChange).toHaveBeenCalledWith({
			model: 'claude-sonnet-5-5',
			providerKey: 'key-anthropic',
		})
		await user.click(screen.getByRole('radio', { name: 'Élevé' }))
		expect(onChange).toHaveBeenCalledWith({ effort: 'Élevé' })
		await user.keyboard('{Escape}')
		await user.type(screen.getByLabelText('Titre'), 'R')
		expect(onChange).toHaveBeenCalledWith({ title: 'R' })
		await chooseValue(user, screen.getByLabelText('Compétences'), 'redaction')
		expect(onChange).toHaveBeenCalledWith({ skills: ['redaction'] })
		await user.click(screen.getByRole('checkbox', { name: 'Notion' }))
		expect(onChange).toHaveBeenCalledWith({ connectors: ['notion'] })
		expect(screen.getByRole('link', { name: 'Connecter GitHub' })).toBeTruthy()
	})

	it('still creates the agent when no provider is connected', async () => {
		const user = userEvent.setup()
		const { onCreate } = await mount({ step: 'config' }, { models: [] })
		expect(await screen.findByText(/Aucun fournisseur connecté/)).toBeTruthy()
		expect(screen.queryByLabelText(/^Modèle :/)).toBeNull()
		await user.click(screen.getByRole('button', { name: "Créer l'agent" }))
		expect(onCreate).toHaveBeenCalledTimes(1)
	})

	it('blocks a second click while the agent is being created', async () => {
		await mount({ step: 'config' }, { busy: true })
		const button = await screen.findByRole('button', { name: 'Création…' })
		expect((button as HTMLButtonElement).disabled).toBe(true)
	})

	it('marks the current step', async () => {
		await mount({ step: 'config' })
		const list = await screen.findByRole('list', { name: 'Étapes de création' })
		expect(
			within(list)
				.getAllByRole('listitem')
				.filter((item) => item.getAttribute('aria-current') === 'step')
				.map((item) => item.textContent),
		).toEqual(['3Configuration'])
	})

	it('goes back to a finished step from the stepper, never forward', async () => {
		const user = userEvent.setup()
		const { onChange } = await mount({ step: 'start' })
		const list = await screen.findByRole('list', { name: 'Étapes de création' })
		expect(
			within(list)
				.getAllByRole('button')
				.map((button) => button.textContent),
		).toEqual(['Nom'])
		await user.click(within(list).getByRole('button', { name: 'Nom' }))
		expect(onChange).toHaveBeenCalledWith({ step: 'name' })
	})

	it('has no accessibility violation on any step', async () => {
		for (const step of ['name', 'start', 'template', 'config'] as const) {
			const view = await mount({ step, skills: ['redaction'] })
			await screen.findByRole('heading', { level: 3 })
			await expectNoAxeViolations(view.container)
			view.unmount()
		}
	})
})
