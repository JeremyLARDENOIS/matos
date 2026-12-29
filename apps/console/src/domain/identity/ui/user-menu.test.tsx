import { render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'
import { initials, UserMenu } from '#/domain/identity/ui/user-menu'

function renderMenu() {
	const onSignOut = vi.fn()
	const onThemeChange = vi.fn()
	render(
		<UserMenu
			displayName="Ada Lovelace"
			email="ada@example.com"
			organizationName="Acme"
			theme="system"
			onThemeChange={onThemeChange}
			onSignOut={onSignOut}
		/>,
	)
	return { onSignOut, onThemeChange, user: userEvent.setup() }
}

async function open(user: ReturnType<typeof userEvent.setup>) {
	const trigger = screen.getByRole('button', {
		name: 'Compte de Ada Lovelace',
	})
	trigger.focus()
	await user.keyboard('{Enter}')
}

describe('UserMenu', () => {
	it('derives initials from the display name', () => {
		expect(initials('Ada Lovelace')).toBe('AL')
		expect(initials('ada')).toBe('AD')
		expect(initials('  ')).toBe('?')
	})

	it('shows the initials, the name and the role on the trigger', () => {
		render(
			<UserMenu
				displayName="Ada Lovelace"
				organizationName="Acme"
				roleLabel="Admin"
				theme="system"
				onThemeChange={vi.fn()}
			/>,
		)

		expect(screen.getByText('AL')).toBeTruthy()
		expect(screen.getByText('Ada Lovelace')).toBeTruthy()
		expect(screen.getByText('Admin · Acme')).toBeTruthy()
	})

	it('shows only the avatar when compact', () => {
		render(
			<UserMenu
				displayName="Ada Lovelace"
				organizationName="Acme"
				compact
				theme="system"
				onThemeChange={vi.fn()}
				onSignOut={vi.fn()}
			/>,
		)

		expect(screen.queryByText('Acme')).toBeNull()
		expect(
			screen.getByRole('button', { name: 'Compte de Ada Lovelace' }),
		).toBeTruthy()
	})

	it('opens with the profile and signs out', async () => {
		const { onSignOut, user } = renderMenu()
		await open(user)

		expect(await screen.findByText('ada@example.com')).toBeTruthy()
		await user.click(screen.getByRole('menuitem', { name: 'Se déconnecter' }))
		expect(onSignOut).toHaveBeenCalledOnce()
	})

	it('offers no sign-out without a session to close', async () => {
		render(
			<UserMenu
				displayName="Ada Lovelace"
				organizationName="Local"
				theme="system"
				onThemeChange={vi.fn()}
			/>,
		)
		await open(userEvent.setup())

		expect(
			screen.queryByRole('menuitem', { name: 'Se déconnecter' }),
		).toBeNull()
	})

	it('marks the current theme and changes it', async () => {
		const { onThemeChange, user } = renderMenu()
		await open(user)

		expect(
			(
				await screen.findByRole('menuitemradio', { name: 'Comme le système' })
			).getAttribute('aria-checked'),
		).toBe('true')
		await user.click(screen.getByRole('menuitemradio', { name: 'Sombre' }))
		expect(onThemeChange).toHaveBeenCalledWith('dark')
	})

	it('opens the personal LLM keys', async () => {
		const onOpenProviderKeys = vi.fn()
		render(
			<UserMenu
				displayName="Ada Lovelace"
				organizationName="Acme"
				theme="system"
				onThemeChange={vi.fn()}
				onOpenProviderKeys={onOpenProviderKeys}
			/>,
		)
		const user = userEvent.setup()
		await open(user)

		await user.click(
			await screen.findByRole('menuitem', { name: 'Mes clés LLM' }),
		)
		expect(onOpenProviderKeys).toHaveBeenCalledOnce()
	})
})
