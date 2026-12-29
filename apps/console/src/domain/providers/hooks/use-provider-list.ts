import {
	useMyProviders,
	useOrgProviders,
} from '#/domain/providers/hooks/use-providers'
import { type Provider, providersOf } from '#/domain/providers/model'

export interface ProviderList {
	providers: ReadonlyArray<Provider>
	loading: boolean
}

export function useProviderList(): ProviderList {
	const organization = useOrgProviders()
	const mine = useMyProviders()
	return {
		providers: [
			...providersOf(organization.data?.providers ?? [], 'organization'),
			...providersOf(mine.data?.providers ?? [], 'personal'),
		],
		loading: mine.isPending || organization.isPending,
	}
}
