import { useMutation, useQueryClient } from '@tanstack/react-query'
import { tanstackApi } from '#/api'
import { interveneErrorMessage } from '#/domain/integrations/intervene/intervene-errors'
import { invalidateCards } from '#/domain/tasks/hooks/use-comment-thread'
import { isApiRequestError } from '#/lib/api-error'

const RUNS_QUERY_KEY = [{ _id: '/api/v1/runs' }] as const

export function useInterveneCard() {
	const queryClient = useQueryClient()
	const mutation = useMutation({
		...tanstackApi.mutation('post', '/api/v1/cards/{card_id}/interventions')
			.mutationOptions,
		onSuccess: () =>
			Promise.all([
				invalidateCards(queryClient),
				queryClient.invalidateQueries({ queryKey: RUNS_QUERY_KEY }),
			]),
		onError: (error) => {
			if (isApiRequestError(error) && error.status === 409) {
				return invalidateCards(queryClient)
			}
		},
	})

	return {
		...mutation,
		errorMessage: interveneErrorMessage(mutation.error),
	}
}
