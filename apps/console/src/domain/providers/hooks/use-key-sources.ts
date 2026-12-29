import {
	type KeySource,
	keySourceOf,
	type ProviderKind,
} from '#/domain/agent-team/harness'
import {
	useMyProviders,
	useOrgProviders,
} from '#/domain/providers/hooks/use-providers'

export function useKeySources(): (kind: ProviderKind) => KeySource {
	const mine = useMyProviders()
	const org = useOrgProviders()
	const personal = mine.isPending ? undefined : (mine.data?.providers ?? [])
	const organization = org.isError ? 'forbidden' : org.data?.providers
	return (kind) => keySourceOf(kind, personal, organization)
}
