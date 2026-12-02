import { useAccessToken } from '#/domain/identity/hooks/use-access-token'
import { isAdminToken } from '#/domain/identity/roles'
import { isSignInDisabled } from '#/lib/runtime-config'

/** Indication pour l'interface seulement : l'API reste l'autorité (403). */
export function useIsAdmin(): boolean {
	const token = useAccessToken()
	// Sans connexion, l'unique utilisateur local est administrateur (comme côté API).
	return isSignInDisabled() || isAdminToken(token)
}
