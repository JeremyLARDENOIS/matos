import { render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'
import { draftOf, emptyDraft, type RoutineDraft } from '#/domain/routines/model'
import { routine } from '#/domain/routines/test-fixtures'
import { RoutineForm } from '#/domain/routines/ui/routine-form'
import { expectNoAxeViolations } from '#/test-utils/axe'
import { fieldValue, pickOption } from '#/test-utils/select'

const AGENTS = [
	{ id: 'a1', name: 'Dev' },
	{ id: 'a2', name: 'Rédacteur' },
]
const PROJECTS = [{ id: 'p1', name: 'Site' }]

const setup = (props: Partial<Parameters<typeof RoutineForm>[0]> = {}) => {
	const onSubmit = vi.fn<(draft: RoutineDraft) => void>()
	const onCancel = vi.fn()
	const view = render(
		<RoutineForm
			mode="create"
			initial={emptyDraft()}
			agents={AGENTS}
			projects={PROJECTS}
			pending={false}
			error={null}
			onSubmit={onSubmit}
			onCancel={onCancel}
			{...props}
		/>,
	)
	return { onSubmit, onCancel, ...view }
}

describe('RoutineForm', () => {
	it('submits the draft built from the filled fields in create mode', async () => {
		const user = userEvent.setup()
		const { onSubmit } = setup()
		await user.click(screen.getByLabelText('Nom'))
		await user.paste('Newsletter produit')
		expect((screen.getByLabelText('Slug') as HTMLInputElement).value).toBe(
			'newsletter-produit',
		)
		await user.click(screen.getByLabelText('Consigne'))
		await user.paste('Rédiger la newsletter.')
		await pickOption(screen.getByLabelText('Agent'), 'Rédacteur')
		await pickOption(screen.getByLabelText('Projet'), 'Site')
		await user.click(screen.getByRole('button', { name: 'Créer la routine' }))
		expect(onSubmit).toHaveBeenCalledTimes(1)
		expect(onSubmit.mock.calls[0]?.[0]).toMatchObject({
			name: 'Newsletter produit',
			slug: 'newsletter-produit',
			prompt: 'Rédiger la newsletter.',
			agentId: 'a2',
			projectId: 'p1',
			enabled: true,
			planned: true,
		})
	})

	it('keeps a typed slug when the name changes', async () => {
		const user = userEvent.setup()
		setup()
		await user.type(screen.getByLabelText('Slug'), 'mon-slug')
		await user.type(screen.getByLabelText('Nom'), 'Autre nom')
		expect((screen.getByLabelText('Slug') as HTMLInputElement).value).toBe(
			'mon-slug',
		)
	})

	it('blocks an invalid draft and says why', async () => {
		const user = userEvent.setup()
		const { onSubmit } = setup()
		await user.click(screen.getByRole('button', { name: 'Créer la routine' }))
		expect(onSubmit).not.toHaveBeenCalled()
		expect(screen.getByText('Donne un nom à la routine.')).toBeTruthy()
	})

	it('prefills from initial in edit mode and hides the creation-only fields', () => {
		const initial = draftOf(
			routine('r1', {
				name: 'Analyse board',
				slug: 'analyse-board',
				prompt: 'Analyser le board.',
				agent_id: 'a1',
			}),
		)
		setup({ mode: 'edit', initial })
		expect(screen.getByLabelText('Nom')).toHaveProperty(
			'value',
			'Analyse board',
		)
		expect(screen.getByLabelText('Slug')).toHaveProperty(
			'value',
			'analyse-board',
		)
		expect(screen.getByLabelText('Consigne')).toHaveProperty(
			'value',
			'Analyser le board.',
		)
		expect(fieldValue(screen.getByLabelText('Agent'))).toBe('a1')
		expect(screen.queryByRole('switch', { name: 'Planifier' })).toBeNull()
		expect(screen.queryByRole('switch', { name: 'Active' })).toBeNull()
		expect(screen.getByRole('form', { name: 'Réglages' })).toBeTruthy()
		expect(screen.getByRole('button', { name: 'Enregistrer' })).toBeTruthy()
	})

	it('disables submit while pending', () => {
		setup({ pending: true })
		expect(
			(
				screen.getByRole('button', {
					name: 'Enregistrement…',
				}) as HTMLButtonElement
			).disabled,
		).toBe(true)
	})

	it('shows the error from the caller', () => {
		setup({ error: 'Slug déjà utilisé.' })
		expect(screen.getByText('Slug déjà utilisé.')).toBeTruthy()
	})

	it('resets the fields and calls onCancel', async () => {
		const user = userEvent.setup()
		const { onCancel } = setup()
		await user.type(screen.getByLabelText('Nom'), 'Brouillon')
		await user.click(screen.getByRole('button', { name: 'Annuler' }))
		expect(onCancel).toHaveBeenCalledTimes(1)
		expect((screen.getByLabelText('Nom') as HTMLInputElement).value).toBe('')
	})

	it('has no accessibility violation', async () => {
		const { container, unmount } = setup()
		await expectNoAxeViolations(container)
		unmount()
		const edit = setup({
			mode: 'edit',
			initial: draftOf(routine('r1', { agent_id: 'a1' })),
		})
		await expectNoAxeViolations(edit.container)
	})
})
