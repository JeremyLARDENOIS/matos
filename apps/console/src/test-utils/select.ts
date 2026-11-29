import { fireEvent, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { expect } from 'vitest'

const isFormSelect = (element: HTMLElement) =>
	element.tagName === 'BUTTON' && element.getAttribute('role') === 'combobox'

/**
 * Ouvre un `FormSelect` et choisit l'option par sa valeur ou son libellé ;
 * attend l'option si les choix arrivent de l'API.
 */
export async function pickOption(
	trigger: HTMLElement,
	valueOrLabel: string | RegExp,
) {
	const user = userEvent.setup()
	await user.click(trigger)
	const list = await screen.findByRole('listbox')
	let match: HTMLElement | undefined
	await waitFor(() => {
		match = within(list)
			.getAllByRole('option')
			.find((option) => {
				const value = option.getAttribute('data-choice') ?? ''
				const text = (option.textContent ?? '').trim()
				return typeof valueOrLabel === 'string'
					? value === valueOrLabel || text === valueOrLabel
					: valueOrLabel.test(text)
			})
		if (!match) throw new Error(`Option introuvable : ${String(valueOrLabel)}`)
	})
	if (match) await user.click(match)
}

/** Comme `fireEvent.change` sur un champ, mais choisit dans un `FormSelect`. */
export async function changeField(
	element: HTMLElement,
	init: { target: { value: string } },
) {
	if (isFormSelect(element)) await pickOption(element, init.target.value)
	else fireEvent.change(element, init)
}

/** La valeur choisie d'un `FormSelect`, ou d'un champ natif. */
export function fieldValue(element: HTMLElement): string {
	return (
		element.getAttribute('data-value') ??
		(element as HTMLInputElement).value ??
		''
	)
}

/** Les libellés des options d'un `FormSelect`, lus en l'ouvrant puis en le refermant. */
export async function optionLabels(trigger: HTMLElement): Promise<string[]> {
	const user = userEvent.setup()
	await user.click(trigger)
	const list = await screen.findByRole('listbox')
	const labels = within(list)
		.getAllByRole('option')
		.map((option) => (option.textContent ?? '').trim())
	await user.keyboard('{Escape}')
	await waitFor(() => expect(screen.queryByRole('listbox')).toBeNull())
	return labels
}
