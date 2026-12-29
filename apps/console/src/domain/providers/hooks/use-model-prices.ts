import { useMutation, useQueryClient } from '@tanstack/react-query'
import { tanstackApi } from '#/api'

const MODELS_PATH = '/api/v1/models'

export function usePutModelPrice() {
	const client = useQueryClient()
	return useMutation({
		...tanstackApi.mutation('patch', '/api/v1/models/price').mutationOptions,
		onSuccess: () =>
			client.invalidateQueries({
				predicate: (query) => {
					const [key] = query.queryKey as [{ _id?: string }?]
					return key?._id === MODELS_PATH
				},
			}),
	})
}
