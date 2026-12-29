import { Page } from '#/components/layout/page'
import { PageHeader } from '#/components/layout/page-header'
import { NotificationSettingsSection } from '#/domain/identity/feature/notification-settings-section'
import { ProvidersManager } from '#/domain/providers/feature/providers-manager'
import { useMyProviderKeys } from '#/domain/providers/hooks/use-providers'

export function ProvidersPage() {
	const api = useMyProviderKeys()
	return (
		<Page className="gap-9">
			<PageHeader
				title="Mes clés LLM"
				description="Tes fournisseurs personnels : ils servent seulement aux tâches que tu lances."
			/>
			<ProvidersManager
				sources={[{ scope: 'personal', api, canManage: true }]}
			/>
			<NotificationSettingsSection />
		</Page>
	)
}
