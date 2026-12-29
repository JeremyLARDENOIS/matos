import { fireEvent, render, screen } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'
import { Composer, ComposerChip } from '#/domain/tasks/ui/composer'

function setup(overrides: Partial<Parameters<typeof Composer>[0]> = {}) {
	const onSubmit = vi.fn()
	const onValueChange = vi.fn()
	render(
		<Composer
			label="Que veux-tu confier à Bernard ?"
			placeholder="Décris ce que tu veux"
			value="Corrige le bug"
			onValueChange={onValueChange}
			onSubmit={onSubmit}
			submitLabel="Envoyer à Bernard"
			attach={<button type="button">Ajouter</button>}
			model="claude-opus-5-5"
			{...overrides}
		/>,
	)
	return { onSubmit, onValueChange }
}

describe('Composer', () => {
	it('labels the field with the question and the send button with the agent', () => {
		setup()
		expect(
			screen.getByRole('textbox', { name: 'Que veux-tu confier à Bernard ?' }),
		).toBeTruthy()
		expect(
			screen.getByRole('button', { name: 'Envoyer à Bernard' }),
		).toBeTruthy()
		expect(screen.getByText('claude-opus-5-5')).toBeTruthy()
	})

	it('sends with Enter and keeps Shift+Enter for a new line', () => {
		const { onSubmit } = setup()
		const field = screen.getByRole('textbox')
		fireEvent.keyDown(field, { key: 'Enter', shiftKey: true })
		expect(onSubmit).not.toHaveBeenCalled()
		fireEvent.keyDown(field, { key: 'Enter' })
		expect(onSubmit).toHaveBeenCalledTimes(1)
	})

	it('lets the caller replace the keyboard handling', () => {
		const onKeyDown = vi.fn()
		const { onSubmit } = setup({ onKeyDown })
		fireEvent.keyDown(screen.getByRole('textbox'), { key: 'Enter' })
		expect(onKeyDown).toHaveBeenCalled()
		expect(onSubmit).not.toHaveBeenCalled()
	})

	it('submits through the send button and reports typing', () => {
		const { onSubmit, onValueChange } = setup()
		fireEvent.change(screen.getByRole('textbox'), {
			target: { value: 'Autre chose' },
		})
		expect(onValueChange).toHaveBeenCalledWith('Autre chose')
		fireEvent.click(screen.getByRole('button', { name: 'Envoyer à Bernard' }))
		expect(onSubmit).toHaveBeenCalledTimes(1)
	})

	it('disables the send button when asked', () => {
		setup({ submitDisabled: true })
		expect(
			(
				screen.getByRole('button', {
					name: 'Envoyer à Bernard',
				}) as HTMLButtonElement
			).disabled,
		).toBe(true)
	})
})

describe('ComposerChip', () => {
	it('removes itself through a named button', () => {
		const onRemove = vi.fn()
		render(<ComposerChip label="autharie/console" mono onRemove={onRemove} />)
		fireEvent.click(
			screen.getByRole('button', { name: 'Retirer autharie/console' }),
		)
		expect(onRemove).toHaveBeenCalledTimes(1)
	})

	it('has no remove button when it cannot be removed', () => {
		render(<ComposerChip label="Projet Matos" />)
		expect(screen.getByText('Projet Matos')).toBeTruthy()
		expect(screen.queryByRole('button')).toBeNull()
	})
})
