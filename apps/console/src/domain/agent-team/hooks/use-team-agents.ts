import {
	type QueryClient,
	useMutation,
	useQuery,
	useQueryClient,
} from '@tanstack/react-query'
import { api, tanstackApi } from '#/api'
import { useIdempotentMutation } from '#/api/idempotency'
import { useAccessToken } from '#/domain/identity/hooks/use-access-token'

function invalidatePath(client: QueryClient, path: string) {
	return client.invalidateQueries({
		predicate: (query) => {
			const [key] = query.queryKey as [{ _id?: string }?]
			return key?._id?.startsWith(path) ?? false
		},
	})
}

export function useTeamAgents(archived = false) {
	const accessToken = useAccessToken()
	return useQuery({
		...tanstackApi.get('/api/v1/team/agents', { query: { archived } })
			.queryOptions,
		enabled: Boolean(accessToken),
	})
}

export function useTeamAgent(agentId: string) {
	const accessToken = useAccessToken()
	return useQuery({
		...tanstackApi.get('/api/v1/team/agents/{agent_id}', {
			path: { agent_id: agentId },
		}).queryOptions,
		enabled: Boolean(accessToken),
	})
}

export function useTeamAgentRevisions(agentId: string, enabled = true) {
	const accessToken = useAccessToken()
	return useQuery({
		...tanstackApi.get('/api/v1/team/agents/{agent_id}/revisions', {
			path: { agent_id: agentId },
		}).queryOptions,
		enabled: Boolean(accessToken) && enabled,
	})
}

export function useTeamAgentIdentity(agentId: string) {
	const accessToken = useAccessToken()
	return useQuery({
		...tanstackApi.get('/api/v1/team/agents/{agent_id}/identity', {
			path: { agent_id: agentId },
		}).queryOptions,
		enabled: Boolean(accessToken),
	})
}

export function useTeamAgentMemory(agentId: string, enabled = true) {
	const accessToken = useAccessToken()
	return useQuery({
		...tanstackApi.get('/api/v1/team/agents/{agent_id}/memory', {
			path: { agent_id: agentId },
		}).queryOptions,
		enabled: Boolean(accessToken) && enabled,
	})
}

export function useReplaceTeamAgentMemory() {
	const client = useQueryClient()
	return useMutation({
		...tanstackApi.mutation('put', '/api/v1/team/agents/{agent_id}/memory')
			.mutationOptions,
		onSuccess: () => invalidatePath(client, '/api/v1/team/agents'),
	})
}

export function useAgentCards(agentId: string) {
	const accessToken = useAccessToken()
	return useQuery({
		...tanstackApi.get('/api/v1/cards', {
			query: { assignee_agent_id: agentId },
		}).queryOptions,
		enabled: Boolean(accessToken),
	})
}

export function useActiveRuns() {
	const accessToken = useAccessToken()
	return useQuery({
		...tanstackApi.get('/api/v1/runs/active').queryOptions,
		enabled: Boolean(accessToken),
	})
}

export function useCreateTeamAgent() {
	const client = useQueryClient()
	return useIdempotentMutation({
		...tanstackApi.mutation('post', '/api/v1/team/agents').mutationOptions,
		onSuccess: () => invalidatePath(client, '/api/v1/team/agents'),
	})
}

export function useImportTeamAgent() {
	const client = useQueryClient()
	return useMutation({
		...tanstackApi.mutation('post', '/api/v1/team/agents/import')
			.mutationOptions,
		onSuccess: () =>
			Promise.all([
				invalidatePath(client, '/api/v1/team/agents'),
				invalidatePath(client, '/api/v1/skills'),
			]),
	})
}

export function useExportTeamAgent() {
	return useMutation({
		mutationFn: (agentId: string) =>
			api.get('/api/v1/team/agents/{agent_id}/export', {
				path: { agent_id: agentId },
			}),
	})
}

export function useUpdateTeamAgent() {
	const client = useQueryClient()
	return useMutation({
		...tanstackApi.mutation('patch', '/api/v1/team/agents/{agent_id}')
			.mutationOptions,
		onSuccess: () => invalidatePath(client, '/api/v1/team/agents'),
	})
}

export function useRestoreTeamAgentRevision() {
	const client = useQueryClient()
	return useMutation({
		...tanstackApi.mutation(
			'post',
			'/api/v1/team/agents/{agent_id}/revisions/{revision}/restore',
		).mutationOptions,
		onSuccess: () => invalidatePath(client, '/api/v1/team/agents'),
	})
}

export function useAgentTemplates(enabled = true) {
	const accessToken = useAccessToken()
	return useQuery({
		...tanstackApi.get('/api/v1/team/agent-templates').queryOptions,
		enabled: Boolean(accessToken) && enabled,
		staleTime: Number.POSITIVE_INFINITY,
	})
}
