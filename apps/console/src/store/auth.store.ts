import { Store } from '@tanstack/store'

export interface AuthStoreState {
	accessToken: string | null
	expiresAt: number | null
	isAuthenticated: boolean
}

const initialState: AuthStoreState = {
	accessToken: null,
	expiresAt: null,
	isAuthenticated: false,
}

export const authStore = new Store<AuthStoreState>(initialState)

export function setAuth(partial: Partial<AuthStoreState>): void {
	authStore.setState((prev) => ({ ...prev, ...partial }))
}

/**
 * Sent where a token is expected when the API runs without sign-in
 * (`AUTH_PROVIDER=none`): the API ignores it, but the realtime link and the
 * API client only start once a token is there.
 */
export const LOCAL_ACCESS_TOKEN = 'local'

export function signInLocally(): void {
	setAuth({
		accessToken: LOCAL_ACCESS_TOKEN,
		expiresAt: null,
		isAuthenticated: true,
	})
}

export function clearAuth(): void {
	authStore.setState(() => initialState)
}
