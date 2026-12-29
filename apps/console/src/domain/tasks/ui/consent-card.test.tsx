import { cleanup, fireEvent, render, screen } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import type { Approval } from '#/domain/approvals/model'
import { ConsentCard } from '#/domain/tasks/ui/consent-card'

afterEach(cleanup)

const approval = (extra: Partial<Approval> = {}): Approval => ({
	id: 'ap-1',
	kind: 'tool_call',
	title: 'Ouvrir une pull request sur acme/site',
	detail: { tool: 'open_pull_request', arguments: { branch: 'fix/x' } },
	status: 'pending',
	on_approve: 'resume_run',
	expires_at: '2026-12-21T10:00:00Z',
	created_at: '2026-12-20T10:00:00Z',
	...extra,
})

describe('ConsentCard', () => {
	it('asks for the decision and says what approving does', () => {
		render(
			<ConsentCard approval={approval()} busy={false} onDecide={vi.fn()} />,
		)
		expect(screen.getByText('Ton accord est demandé')).toBeTruthy()
		expect(
			screen.getByRole('heading', {
				name: 'Ouvrir une pull request sur acme/site',
			}),
		).toBeTruthy()
		expect(screen.getByText('open_pull_request')).toBeTruthy()
		expect(screen.getByText(/Autoriser relance l'agent/)).toBeTruthy()
		expect(screen.getByText(/inscrite au journal d'audit/)).toBeTruthy()
	})

	it('sends the decision and locks the buttons while busy', () => {
		const onDecide = vi.fn()
		const { rerender } = render(
			<ConsentCard approval={approval()} busy={false} onDecide={onDecide} />,
		)
		fireEvent.click(screen.getByRole('button', { name: /^Autoriser/ }))
		fireEvent.click(screen.getByRole('button', { name: /^Refuser/ }))
		expect(onDecide.mock.calls).toEqual([
			['ap-1', 'approve'],
			['ap-1', 'reject'],
		])
		rerender(<ConsentCard approval={approval()} busy onDecide={onDecide} />)
		expect(
			(screen.getByRole('button', { name: /^Autoriser/ }) as HTMLButtonElement)
				.disabled,
		).toBe(true)
	})

	it('shows the plan of a repository change', () => {
		render(
			<ConsentCard
				approval={approval({
					kind: 'repository_change',
					on_approve: 'apply_plan',
					detail: {
						repository: 'acme/site',
						base_branch: 'main',
						plan: 'Corriger le menu',
						truncated: false,
					},
				})}
				busy={false}
				onDecide={vi.fn()}
			/>,
		)
		expect(screen.getByRole('region', { name: 'Plan' }).textContent).toContain(
			'Corriger le menu',
		)
		expect(screen.getByText('main')).toBeTruthy()
	})
})
