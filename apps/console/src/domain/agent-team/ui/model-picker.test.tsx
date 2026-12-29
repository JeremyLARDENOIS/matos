import { render, screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'
import { ModelPicker } from '#/domain/agent-team/ui/model-picker'
import { expectNoAxeViolations } from '#/test-utils/axe'
import { choiceGroup } from '#/test-utils/harnesses'

const TEAM = choiceGroup('anthropic', 'Équipe', [
	'claude-opus-5-5',
	'claude-sonnet-5-5',
])
const CODEX = choiceGroup('openai', 'Produit', ['gpt-6-sol', 'gpt-6-mini'])

async function open(extra: Partial<Parameters<typeof ModelPicker>[0]> = {}) {
	const user = userEvent.setup()
	const onChange = vi.fn()
	render(
		<ModelPicker
			label="Modèle"
			groups={[TEAM, CODEX]}
			value={{ model: '', providerKey: '' }}
			placeholder="Choisir un modèle"
			onChange={onChange}
			{...extra}
		/>,
	)
	await user.click(screen.getByRole('button', { name: /^Modèle :/ }))
	return { user, onChange }
}

const options = () =>
	screen.getAllByRole('option').map((option) => option.textContent)

describe('ModelPicker', () => {
	it('lists the models of one provider at a time', async () => {
		const { user, onChange } = await open()
		expect(options()).toEqual(['Claude Opus 5.5', 'Claude Sonnet 5.5'])
		await user.click(screen.getByRole('button', { name: CODEX.label }))
		expect(options()).toEqual(['GPT-6 Sol', 'GPT-6 Mini'])
		await user.click(screen.getByRole('option', { name: 'GPT-6 Mini' }))
		expect(onChange).toHaveBeenCalledWith({
			model: 'gpt-6-mini',
			providerKey: 'key-openai',
		})
		expect(screen.queryByRole('listbox')).toBeNull()
	})

	it('tags what a model reads besides text, and nothing when it is unknown', async () => {
		await open({
			inputsOf: (kind, model) =>
				kind === 'anthropic' && model === 'claude-opus-5-5'
					? ['image', 'pdf']
					: [],
		})
		const tagged = screen.getByRole('option', {
			name: 'Claude Opus 5.5, lit aussi : Image, PDF',
		})
		expect(within(tagged).getByText('Image')).toBeTruthy()
		expect(within(tagged).getByText('PDF')).toBeTruthy()
		expect(
			screen.getByRole('option', { name: 'Claude Sonnet 5.5' }).textContent,
		).toBe('Claude Sonnet 5.5')
		await expectNoAxeViolations(document.body)
	})

	it('opens on the current choice', async () => {
		await open({ value: { model: 'gpt-6-sol', providerKey: 'key-openai' } })
		expect(
			screen
				.getByRole('option', { name: 'GPT-6 Sol' })
				.getAttribute('aria-selected'),
		).toBe('true')
	})

	it('opens on a provider of the model when none is chosen', async () => {
		await open({ value: { model: 'gpt-6-sol', providerKey: '' } })
		expect(options()).toEqual(['GPT-6 Sol', 'GPT-6 Mini'])
		expect(screen.queryByRole('option', { selected: true })).toBeNull()
	})

	it('searches every provider and chooses from the keyboard', async () => {
		const { user, onChange } = await open()
		await user.keyboard('mini')
		expect(options()).toEqual(['GPT-6 Mini'])
		await user.clear(screen.getByRole('combobox'))
		await user.keyboard('zzz')
		expect(screen.getByText('Aucun modèle ne correspond')).toBeTruthy()
		await user.clear(screen.getByRole('combobox'))
		await user.keyboard('{ArrowDown}{Enter}')
		expect(onChange).toHaveBeenCalledWith({
			model: 'claude-sonnet-5-5',
			providerKey: 'key-anthropic',
		})
	})

	it('matches model names in every provider before provider names', async () => {
		const perso = choiceGroup('anthropic', 'Perso', [
			'claude-opus-5-5',
			'claude-sonnet-5-5',
		])
		const { user } = await open({ groups: [perso, CODEX] })
		await user.keyboard('so')
		expect(options()).toEqual(['Claude Sonnet 5.5', 'GPT-6 Sol'])
		await user.clear(screen.getByRole('combobox'))
		await user.keyboard('perso')
		expect(options()).toEqual(['Claude Opus 5.5', 'Claude Sonnet 5.5'])
		await user.clear(screen.getByRole('combobox'))
		await user.keyboard('produit mini')
		expect(options()).toEqual(['GPT-6 Mini'])
	})

	it('sets the reasoning effort next to the model and stays open', async () => {
		const onEffort = vi.fn()
		const { user } = await open({
			effort: { value: 'Auto', onChange: onEffort },
		})
		const efforts = screen.getByRole('radiogroup', { name: 'Réflexion' })
		expect(
			within(efforts).getByRole('radio', { name: 'Auto', checked: true }),
		).toBeTruthy()
		await user.click(within(efforts).getByRole('radio', { name: 'Élevé' }))
		expect(onEffort).toHaveBeenCalledWith('Élevé')
		await user.click(screen.getByRole('option', { name: 'Claude Opus 5.5' }))
		expect(screen.getByRole('listbox')).toBeTruthy()
		await expectNoAxeViolations(document.body)
	})

	it('locks the effort while there is no model to apply it to', async () => {
		const onEffort = vi.fn()
		const { user } = await open({
			effort: { value: 'Auto', disabled: true, onChange: onEffort },
		})
		await user.click(screen.getByRole('radio', { name: 'Élevé' }))
		expect(onEffort).not.toHaveBeenCalled()
	})

	it('says when no provider has a model to offer', async () => {
		await open({ groups: [] })
		expect(
			screen.getByText('Aucun fournisseur ne propose de modèle ici'),
		).toBeTruthy()
		expect(screen.queryByRole('group', { name: 'Fournisseurs' })).toBeNull()
	})

	it('removes an optional choice', async () => {
		const onClear = vi.fn()
		const { user } = await open({
			value: { model: 'gpt-6-sol', providerKey: 'key-openai' },
			clear: { label: 'Retirer le modèle de repli', onClear },
		})
		await user.click(
			screen.getByRole('button', { name: 'Retirer le modèle de repli' }),
		)
		expect(onClear).toHaveBeenCalledTimes(1)
	})
})
