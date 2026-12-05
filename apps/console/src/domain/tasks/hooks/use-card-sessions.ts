import {
	type QueryClient,
	useMutation,
	useQuery,
	useQueryClient,
} from '@tanstack/react-query'
import { tanstackApi } from '#/api'
import { useAccessToken } from '#/domain/identity/hooks/use-access-token'

const SESSIONS_PATH = '/api/v1/cards/{card_id}/sessions'

/** Les sessions de la tâche sur les runners, de la plus récente à la plus ancienne. */
export function useCardSessions(cardId: string) {
	const accessToken = useAccessToken()
	return useQuery({
		...tanstackApi.get(SESSIONS_PATH, { path: { card_id: cardId } })
			.queryOptions,
		enabled: cardId !== '' && Boolean(accessToken),
	})
}

function invalidateSessions(client: QueryClient) {
	return client.invalidateQueries({
		predicate: (query) => {
			const [key] = query.queryKey as [{ _id?: string }?]
			return key?._id === SESSIONS_PATH
		},
	})
}

export interface CloseSessionVars {
	cardId: string
	sessionId: string
}

/** « Repartir de zéro » : clôt la session ; le prochain tour en ouvre une neuve. */
export function useCloseSession() {
	const client = useQueryClient()
	const close = tanstackApi.mutation(
		'post',
		'/api/v1/cards/{card_id}/sessions/{session_id}/close',
	)
	return useMutation({
		mutationKey: close.mutationKey,
		mutationFn: ({ cardId, sessionId }: CloseSessionVars) =>
			close.mutationOptions.mutationFn({
				path: { card_id: cardId, session_id: sessionId },
			}),
		onSuccess: () => invalidateSessions(client),
	})
}

export function closeSessionError(error: unknown): string {
	return (error as { status?: number } | null)?.status === 409
		? 'Impossible de repartir de zéro : un tour est en cours, ou la session est déjà close.'
		: 'La clôture de la session a échoué. Réessaie.'
}
