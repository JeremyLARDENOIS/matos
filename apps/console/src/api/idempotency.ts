import {
	type UseMutationOptions,
	type UseMutationResult,
	useMutation,
} from '@tanstack/react-query'
import { useCallback, useRef } from 'react'
import { isApiRequestError } from '#/lib/api-error'

export const IDEMPOTENCY_HEADER = 'Idempotency-Key'

interface WithHeader {
	header?: Record<string, unknown>
}

export function keepsKey(error: unknown): boolean {
	if (!isApiRequestError(error)) return true
	return error.status >= 500 || error.code === 'idempotency_in_progress'
}

export function idempotencyKeyOf(variables: unknown): string | undefined {
	const key = (variables as WithHeader | undefined)?.header?.[
		IDEMPOTENCY_HEADER
	]
	return typeof key === 'string' ? key : undefined
}

export function withIdempotencyKey<TVars extends object>(
	variables: TVars,
	key: string,
): TVars {
	const header = {
		...(variables as WithHeader).header,
		[IDEMPOTENCY_HEADER]: key,
	}
	return { ...variables, header }
}

export function useIdempotentMutation<
	TData,
	TError,
	TVars extends object,
	TContext = unknown,
>(
	options: UseMutationOptions<TData, TError, TVars, TContext>,
): UseMutationResult<TData, TError, TVars, TContext> {
	const key = useRef<string | null>(null)
	const mutation = useMutation<TData, TError, TVars, TContext>({
		...options,
		onSettled: (data, error, variables, onMutateResult, context) => {
			const sent = idempotencyKeyOf(variables)
			if (sent === key.current && (error === null || !keepsKey(error))) {
				key.current = null
			}
			return options.onSettled?.(
				data,
				error,
				variables,
				onMutateResult,
				context,
			)
		},
	})
	const keyed = useCallback((variables: TVars): TVars => {
		const given = idempotencyKeyOf(variables)
		if (given) return variables
		key.current ??= crypto.randomUUID()
		return withIdempotencyKey(variables, key.current)
	}, [])
	const { mutate, mutateAsync } = mutation
	const keyedMutate = useCallback(
		(...[variables, mutateOptions]: Parameters<typeof mutate>) =>
			mutate(keyed(variables as TVars), mutateOptions),
		[mutate, keyed],
	) as typeof mutate
	const keyedMutateAsync = useCallback(
		(...[variables, mutateOptions]: Parameters<typeof mutateAsync>) =>
			mutateAsync(keyed(variables as TVars), mutateOptions),
		[mutateAsync, keyed],
	) as typeof mutateAsync
	return { ...mutation, mutate: keyedMutate, mutateAsync: keyedMutateAsync }
}
