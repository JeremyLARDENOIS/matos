import { SectionCard } from '#/components/layout/section-card'
import { IntegrationJournal } from '#/domain/integrations/journal/integration-journal'
import { useCardIntegrationActions } from '#/domain/integrations/journal/use-integration-actions'

interface Props {
	cardId: string
	polling: boolean
}

export function CardJournal({ cardId, polling }: Props) {
	const journal = useCardIntegrationActions(cardId, polling)
	if (journal.isError) {
		return (
			<SectionCard title="Journal des actions" headingLevel="h2">
				<p className="text-[13px] text-muted-foreground">
					Impossible de charger le journal des actions.
				</p>
			</SectionCard>
		)
	}
	const items = journal.data?.items
	if (!items || items.length === 0) return null

	return (
		<SectionCard title="Journal des actions" headingLevel="h2" flush>
			<IntegrationJournal actions={items} revert={{ locked: polling }} />
		</SectionCard>
	)
}
