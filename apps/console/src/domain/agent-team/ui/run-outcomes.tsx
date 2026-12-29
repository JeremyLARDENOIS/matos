import { Skeleton } from '#/components/ui/skeleton'
import type { UsageTotal } from '#/domain/agent-team/agent-usage'
import type { AgentUsageView } from '#/domain/agent-team/hooks/use-agent-usage'
import { DetailSection } from '#/domain/agent-team/ui/panel'
import { formatCount, formatDurationTrimmed, formatPercent } from '#/lib/format'
import { cn } from '#/lib/utils'

interface Props {
	total: UsageTotal
	status: AgentUsageView['status']
}

export const OUTCOMES = [
	{ key: 'succeeded', label: 'Réussies', tone: 'bg-primary' },
	{ key: 'failed', label: 'Échouées', tone: 'bg-signal-danger' },
	{ key: 'other', label: 'Annulées ou en cours', tone: 'bg-chart-other' },
] as const

export function RunOutcomes({ total, status }: Props) {
	return (
		<DetailSection title="Résultats">
			{status === 'loading' ? (
				<Skeleton className="h-[120px] w-full" />
			) : status === 'error' ? (
				<p className="m-0 text-muted-foreground">Résultats indisponibles.</p>
			) : total.runs === 0 ? (
				<p className="m-0 text-muted-foreground">
					Aucune exécution sur la période.
				</p>
			) : (
				<div className="flex flex-col gap-2.5">
					<p className="m-0 flex items-baseline gap-2">
						<b className="text-[20px] leading-none font-semibold tracking-[-0.02em]">
							{total.successRate === null
								? '—'
								: formatPercent(total.successRate)}
						</b>
						<span className="text-muted-foreground">de réussite</span>
					</p>
					<div aria-hidden="true" className="flex h-2.5 gap-0.5">
						{OUTCOMES.filter(({ key }) => total[key] > 0).map(
							({ key, tone }) => (
								<span
									key={key}
									className={cn(
										'min-w-1 first:rounded-l-[4px] last:rounded-r-[4px]',
										tone,
									)}
									style={{ flexGrow: total[key], flexBasis: 0 }}
								/>
							),
						)}
					</div>
					<dl className="m-0 flex flex-col gap-0.5">
						{OUTCOMES.map(({ key, label, tone }) => (
							<div key={key} className="flex items-center gap-2">
								<span
									aria-hidden="true"
									className={cn('size-2.5 shrink-0 rounded-[3px]', tone)}
								/>
								<dt className="flex-1 text-muted-foreground">{label}</dt>
								<dd className="figures m-0 font-medium">
									{formatCount(total[key])}
								</dd>
							</div>
						))}
						{total.medianMs === null ? null : (
							<div className="mt-1.5 flex items-center gap-2 border-t pt-2">
								<dt className="flex-1 text-muted-foreground">Durée médiane</dt>
								<dd className="figures m-0 font-medium">
									{formatDurationTrimmed(total.medianMs)}
								</dd>
							</div>
						)}
					</dl>
				</div>
			)}
		</DetailSection>
	)
}
