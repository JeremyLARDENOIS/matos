import { useQuery } from '@tanstack/react-query'
import { tanstackApi } from '#/api'
import { useAccessToken } from '#/domain/identity/hooks/use-access-token'

export function useMembers() {
	const accessToken = useAccessToken()
	return useQuery({
		...tanstackApi.get('/api/v1/members').queryOptions,
		enabled: Boolean(accessToken),
	})
}
