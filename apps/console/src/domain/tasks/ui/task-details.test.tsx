import { fireEvent, screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'
import { renderAtPath } from '#/components/layout/test-router'
import { toTask } from '#/domain/tasks/model'
import { card } from '#/domain/tasks/test-fixtures'
import {
	TaskDetails,
	type TaskDetailsProps,
} from '#/domain/tasks/ui/task-details'
import { pickOption } from '#/test-utils/select'

const ID = '11111111-aaaa-4000-8000-000000000001'

const props = (extra: Partial<TaskDetailsProps> = {}): TaskDetailsProps => ({
	task: toTask(card(ID, { repositories: ['acme/site'], priority: 'urgent' })),
	agent: { name: 'Exécutant', hue: 124, model: 'claude-test' },
	author: 'Nathaël',
	parentShortId: null,
	subtasks: [],
	startedAt: null,
	usage: null,
	grants: { repositories: 2, connectors: 0 },
	pendingDecisions: 0,
	members: [
		{ subject: 'u-1', name: 'Nathaël', last_seen_at: '2026-12-01T00:00:00Z' },
		{ subject: 'u-2', name: 'Inès', last_seen_at: '2026-12-01T00:00:00Z' },
	],
	clients: [
		{
			id: 'c-1',
			name: 'Acme',
			aliases: [],
			archived: false,
			created_at: '2026-12-01T00:00:00Z',
			created_by: 'u',
			notes: '',
			updated_at: '2026-12-01T00:00:00Z',
		},
	],
	onPatch: () => {},
	...extra,
})

const show = (extra: Partial<TaskDetailsProps> = {}) =>
	renderAtPath(<TaskDetails {...props(extra)} />, '/', ['/audit/{-$tab}'])

describe('TaskDetails', () => {
	it('lists the properties of the task', async () => {
		await show()
		const panel = screen.getByRole('complementary', {
			name: 'Détails de la tâche',
		})
		const value = (label: string) =>
			within(panel).getByText(label).nextElementSibling?.textContent
		expect(value('Agent')).toBe('Exécutant')
		expect(value('Modèle')).toBe('claude-test')
		expect(value('Dépôt')).toBe('acme/site')
		expect(value('Priorité')).toBe('Urgente')
		expect(value('Origine')).toBe('Nathaël')
		expect(within(panel).queryByText('Jetons')).toBeNull()
	})

	it('shows the usage of the running run', async () => {
		await show({ usage: { tokens: 41_200, costMicros: 420_000 } })
		expect(screen.getByText('41,2 k')).toBeTruthy()
		expect(screen.getByText('Coût')).toBeTruthy()
	})

	it('derives the guardrails from the grants and the pending decisions', async () => {
		await show({ pendingDecisions: 2, task: toTask(card(ID)) })
		expect(screen.getByText('Accès limité à 2 dépôts autorisés')).toBeTruthy()
		expect(screen.getByText('Aucun connecteur autorisé')).toBeTruthy()
		expect(screen.getByText('2 décisions attendent ton accord')).toBeTruthy()
	})

	it('says the repositories chosen for the task replace the grants', async () => {
		await show()
		expect(
			screen.getByText('Accès limité à 1 dépôt choisi pour cette tâche'),
		).toBeTruthy()
	})

	it('says nothing runs without an agent', async () => {
		await show({ agent: null, grants: null })
		expect(screen.getByText('Non assignée')).toBeTruthy()
		expect(
			screen.getByText("Aucun agent assigné : rien ne s'exécute"),
		).toBeTruthy()
	})

	describe('editing', () => {
		const withCard = (
			extra: Partial<ReturnType<typeof card>>,
			onPatch = vi.fn(),
		) => {
			void show({ task: toTask(card(ID, extra)), onPatch })
			return onPatch
		}

		const CRITERIA = [
			{ text: 'Tests verts', done: false },
			{ text: 'Doc à jour', done: true },
		]

		it('lists the criteria and checks one at once', async () => {
			const onPatch = withCard({ acceptance_criteria: CRITERIA })
			const box = await screen.findByRole('checkbox', {
				name: 'Critère : Tests verts',
			})
			expect(
				screen
					.getByRole('checkbox', { name: 'Critère : Doc à jour' })
					.getAttribute('aria-checked'),
			).toBe('true')
			await userEvent.click(box)
			expect(onPatch).toHaveBeenCalledWith({
				acceptance_criteria: [
					{ text: 'Tests verts', done: true },
					{ text: 'Doc à jour', done: true },
				],
			})
		})

		it('adds, edits and removes a criterion', async () => {
			const onPatch = withCard({ acceptance_criteria: CRITERIA })
			const user = userEvent.setup()
			await user.type(
				await screen.findByLabelText('Nouveau critère'),
				'Revue{Enter}',
			)
			expect(onPatch).toHaveBeenLastCalledWith({
				acceptance_criteria: [...CRITERIA, { text: 'Revue', done: false }],
			})
			await user.click(
				screen.getByRole('button', {
					name: 'Modifier le critère : Tests verts',
				}),
			)
			const input = screen.getByLabelText('Texte du critère')
			await user.clear(input)
			await user.type(input, 'Tests rapides{Enter}')
			expect(onPatch).toHaveBeenLastCalledWith({
				acceptance_criteria: [
					{ text: 'Tests rapides', done: false },
					CRITERIA[1],
				],
			})
			await user.click(
				screen.getByRole('button', { name: 'Retirer le critère : Doc à jour' }),
			)
			expect(onPatch).toHaveBeenLastCalledWith({
				acceptance_criteria: [CRITERIA[0]],
			})
		})

		it('refuses a 21st criterion', async () => {
			const twenty = Array.from({ length: 20 }, (_, i) => ({
				text: `Critère ${i}`,
				done: false,
			}))
			const onPatch = withCard({ acceptance_criteria: twenty })
			expect(await screen.findByText(/limite de 20 critères/)).toBeTruthy()
			expect(screen.queryByLabelText('Nouveau critère')).toBeNull()
			expect(onPatch).not.toHaveBeenCalled()
		})

		it('saves the description on blur and on Ctrl+Enter', async () => {
			const onPatch = withCard({ description: 'Avant' })
			const user = userEvent.setup()
			await user.click(
				await screen.findByRole('button', { name: 'Modifier la description' }),
			)
			const area = screen.getByLabelText('Description')
			await user.clear(area)
			await user.type(area, 'Après')
			fireEvent.blur(area)
			expect(onPatch).toHaveBeenCalledTimes(1)
			expect(onPatch).toHaveBeenCalledWith({ description: 'Après' })
			await user.click(
				screen.getByRole('button', { name: 'Modifier la description' }),
			)
			const again = screen.getByLabelText('Description')
			await user.type(again, ' encore')
			fireEvent.keyDown(again, { key: 'Enter', ctrlKey: true })
			expect(onPatch).toHaveBeenCalledTimes(2)
		})

		it('draws a fenced block of the description as code and edits its source', async () => {
			withCard({ description: 'Reçu\n\n```json\n{"a": 1}\n```' })
			const user = userEvent.setup()
			const edit = await screen.findByRole('button', {
				name: 'Modifier la description',
			})
			expect(document.querySelector('pre code')?.textContent).toBe('{"a": 1}')
			expect(edit.querySelector('pre')).toBeNull()
			await user.click(edit)
			expect(
				(screen.getByLabelText('Description') as HTMLTextAreaElement).value,
			).toContain('```json')
		})

		it('cancels the description on Escape without a request', async () => {
			const onPatch = withCard({ description: 'Avant' })
			const user = userEvent.setup()
			await user.click(
				await screen.findByRole('button', { name: 'Modifier la description' }),
			)
			await user.type(screen.getByLabelText('Description'), ' modifié')
			await user.keyboard('{Escape}')
			expect(screen.queryByLabelText('Description')).toBeNull()
			expect(screen.getByText('Avant')).toBeTruthy()
			expect(onPatch).not.toHaveBeenCalled()
		})

		it('sends only the changed field for priority, estimate, owner and client', async () => {
			const onPatch = withCard({})
			await pickOption(await screen.findByLabelText('Priorité'), 'urgent')
			expect(onPatch).toHaveBeenLastCalledWith({ priority: 'urgent' })
			await pickOption(screen.getByLabelText('Estimation'), 'm')
			expect(onPatch).toHaveBeenLastCalledWith({ estimate: 'm' })
			await pickOption(screen.getByLabelText('Responsable'), 'u-2')
			expect(onPatch).toHaveBeenLastCalledWith({ assignee_subject: 'u-2' })
			await pickOption(screen.getByLabelText('Client'), 'c-1')
			expect(onPatch).toHaveBeenLastCalledWith({ client_id: 'c-1' })
		})

		it('sends null when clearing estimate, owner, client and due date', async () => {
			const onPatch = withCard({
				estimate: 'l',
				assignee_subject: 'u-1',
				client: { id: 'c-1', name: 'Acme' },
				due_date: '2026-12-31',
			})
			await pickOption(await screen.findByLabelText('Estimation'), 'Aucune')
			expect(onPatch).toHaveBeenLastCalledWith({ estimate: null })
			await pickOption(screen.getByLabelText('Responsable'), 'Personne')
			expect(onPatch).toHaveBeenLastCalledWith({ assignee_subject: null })
			await pickOption(screen.getByLabelText('Client'), 'Aucun')
			expect(onPatch).toHaveBeenLastCalledWith({ client_id: null })
			fireEvent.change(screen.getByLabelText('Échéance'), {
				target: { value: '' },
			})
			expect(onPatch).toHaveBeenLastCalledWith({ due_date: null })
		})

		it('sends the due date', async () => {
			const onPatch = withCard({})
			fireEvent.change(await screen.findByLabelText('Échéance'), {
				target: { value: '2027-01-15' },
			})
			expect(onPatch).toHaveBeenCalledWith({ due_date: '2027-01-15' })
		})

		it('keeps the due date while a date is half typed', async () => {
			const onPatch = withCard({ due_date: '2026-12-31' })
			const input = await screen.findByLabelText('Échéance')
			Object.defineProperty(input, 'validity', {
				value: { badInput: true },
				configurable: true,
			})
			fireEvent.change(input, { target: { value: '' } })
			expect(onPatch).not.toHaveBeenCalled()
		})

		it('adds and removes labels within the limits', async () => {
			const onPatch = withCard({ labels: ['a', 'b'] })
			const user = userEvent.setup()
			await user.type(
				await screen.findByLabelText('Nouvelle étiquette'),
				'c{Enter}',
			)
			expect(onPatch).toHaveBeenLastCalledWith({ labels: ['a', 'b', 'c'] })
			await user.click(
				screen.getByRole('button', { name: "Retirer l'étiquette a" }),
			)
			expect(onPatch).toHaveBeenLastCalledWith({ labels: ['b'] })
			expect(
				screen.getByLabelText('Nouvelle étiquette').getAttribute('maxlength'),
			).toBe('30')
		})

		it('stops adding at ten labels', async () => {
			withCard({ labels: Array.from({ length: 10 }, (_, i) => `l${i}`) })
			expect(await screen.findByText(/Limite de 10 étiquettes/)).toBeTruthy()
			expect(screen.queryByLabelText('Nouvelle étiquette')).toBeNull()
		})
	})
})
