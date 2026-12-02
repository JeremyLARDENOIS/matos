import { Loader2 } from 'lucide-react'
import type { User } from 'oidc-client-ts'
import { useEffect, useState } from 'react'
import { AuthProvider } from 'react-oidc-context'
import { syncApiBaseUrl } from '#/api'
import { AuthTokenSync } from '#/components/auth-token-sync'
import { getUserManager, isSigninCallback } from '#/lib/oidc'
import { isSignInDisabled, loadRuntimeConfig } from '#/lib/runtime-config'
import { signInLocally } from '#/store/auth.store'

interface Props {
	children: React.ReactNode
}

export function onSigninCallback(_user: User | undefined) {
	window.history.replaceState({}, document.title, '/callback')
}

export function ConfigGate({ children }: Props) {
	const [ready, setReady] = useState(false)

	useEffect(() => {
		void loadRuntimeConfig().finally(() => {
			syncApiBaseUrl()
			if (isSignInDisabled()) signInLocally()
			setReady(true)
		})
	}, [])

	if (!ready) {
		return (
			<output className="flex min-h-dvh items-center justify-center bg-background">
				<Loader2
					aria-hidden="true"
					className="size-5 animate-spin text-muted-foreground"
				/>
				<span className="sr-only">Chargement…</span>
			</output>
		)
	}

	const userManager = getUserManager()
	if (!userManager) {
		return <>{children}</>
	}

	return (
		<AuthProvider
			userManager={userManager}
			onSigninCallback={onSigninCallback}
			skipSigninCallback={
				!isSigninCallback(window.location, userManager.settings.redirect_uri)
			}
		>
			<AuthTokenSync />
			{children}
		</AuthProvider>
	)
}
