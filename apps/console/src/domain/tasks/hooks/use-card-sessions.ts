import {
	type QueryClient,
	useMutation,
	useQuery,
	useQueryClient,
} from '@tanstack/react-query'
import { tanstackApi } from '#/api'
import { useAccessToken } from '#/domain/identity/hooks/use-access-token'
import { isApiRequestError } from '#/lib/api-error'

const SESSIONS_PATH = '/api/v1/cards/{card_id}/sessions'

/** Les sessions de la tâche sur les runners, de la plus récente à la plus ancienne. */
export function useCardSessions(cardId: string) {
	const accessToken = useAccessToken()
	return useQuery({
		...tanstackApi.get(SESSIONS_PATH, { path: { card_id: cardId } })
			.queryOptions,
		enabled: cardId !== '' && Boolean(accessToken),
		// The runner's answer to an integration, and the review loop's turns,
		// come later: look again until they land.
		refetchInterval: (query) =>
			query.state.data?.items.some(
				(session) =>
					session.integration?.pending ||
					session.review?.state === 'reviewing' ||
					session.review?.state === 'correcting',
			)
				? INTEGRATION_POLL_MS
				: false,
	})
}

const INTEGRATION_POLL_MS = 5_000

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

export interface ReviewSessionVars {
	cardId: string
	sessionId: string
}

/** « Relire » : un autre agent relit le travail commité de la session. */
export function useReviewSession() {
	const client = useQueryClient()
	const review = tanstackApi.mutation(
		'post',
		'/api/v1/cards/{card_id}/sessions/{session_id}/review',
	)
	return useMutation({
		mutationKey: review.mutationKey,
		mutationFn: ({ cardId, sessionId }: ReviewSessionVars) =>
			review.mutationOptions.mutationFn({
				path: { card_id: cardId, session_id: sessionId },
			}),
		onSuccess: () => invalidateSessions(client),
	})
}

export function reviewSessionError(error: unknown): string {
	if (isApiRequestError(error) && error.status === 409) {
		return `Relecture impossible : ${error.message}.`
	}
	return "La relecture n'a pas pu être demandée. Réessaie."
}

export type IntegrationMode = 'pull_request' | 'direct'

export interface IntegrateSessionVars {
	cardId: string
	sessionId: string
	mode: IntegrationMode
	/** Vide : la branche par défaut de l'API, sinon la branche de base de la session. */
	targetBranch: string
}

/** « Intégrer » : le runner de la session intègre sa branche, par pull request ou push direct. */
export function useIntegrateSession() {
	const client = useQueryClient()
	const integrate = tanstackApi.mutation(
		'post',
		'/api/v1/cards/{card_id}/sessions/{session_id}/integrate',
	)
	return useMutation({
		mutationKey: integrate.mutationKey,
		mutationFn: ({
			cardId,
			sessionId,
			mode,
			targetBranch,
		}: IntegrateSessionVars) =>
			integrate.mutationOptions.mutationFn({
				path: { card_id: cardId, session_id: sessionId },
				body: {
					mode,
					target_branch:
						targetBranch.trim() === '' ? null : targetBranch.trim(),
				},
			}),
		onSuccess: () => invalidateSessions(client),
	})
}

export function integrateSessionError(error: unknown): string {
	if (!isApiRequestError(error)) {
		return "L'intégration n'a pas pu être demandée. Réessaie."
	}
	switch (error.status) {
		case 409:
			return `Intégration impossible : ${error.message}.`
		case 422:
			return `Intégration refusée : ${error.message}.`
		case 503:
			return "Le runner n'a pas pu être joint. Réessaie."
		default:
			return "L'intégration n'a pas pu être demandée. Réessaie."
	}
}
