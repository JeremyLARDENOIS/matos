import { Page } from '#/components/layout/page'
import { PageHeader } from '#/components/layout/page-header'
import { useIsAdmin } from '#/domain/identity/hooks/use-is-admin'
import { ModelPricesSection } from '#/domain/providers/feature/model-prices-section'
import { ModelRolesSection } from '#/domain/providers/feature/model-roles-section'
import { ProvidersManager } from '#/domain/providers/feature/providers-manager'
import {
	useMyProviderKeys,
	useOrgProviderKeys,
} from '#/domain/providers/hooks/use-providers'

export function OrganizationProvidersPage() {
	const organization = useOrgProviderKeys()
	const personal = useMyProviderKeys()
	const admin = useIsAdmin()
	return (
		<Page className="gap-9">
			<PageHeader
				title="Modèles"
				description="Les fournisseurs, et le modèle de chaque étape."
			/>
			<ProvidersManager
				sources={[
					{ scope: 'organization', api: organization, canManage: admin },
					{ scope: 'personal', api: personal, canManage: true },
				]}
			/>
			<ModelRolesSection canManage={admin} />
			{admin ? <ModelPricesSection canManage /> : null}
		</Page>
	)
}
