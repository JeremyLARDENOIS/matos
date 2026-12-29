import {
	kindName,
	type ProviderGroup,
	type ProviderScope,
	type RoutingStrategy,
	SCOPE_NAMES,
	STRATEGIES,
} from '#/domain/providers/model'

export interface RoutedGroup {
	scope: ProviderScope
	group: ProviderGroup
}

interface Props {
	groups: ReadonlyArray<RoutedGroup>
	busy: boolean
	onStrategy: (routed: RoutedGroup, strategy: RoutingStrategy) => void
}

export function ProviderRouting({ groups, busy, onStrategy }: Props) {
	if (groups.length === 0) return null
	return (
		<details className="mt-3 text-[13px]">
			<summary className="w-fit cursor-pointer text-muted-foreground">
				Réglages avancés
			</summary>
			<p className="m-0 mt-2 mb-3 max-w-[70ch] text-muted-foreground">
				Une étape, ou un agent sans fournisseur choisi, peut utiliser n'importe
				lequel de tes fournisseurs du même type. Choisis dans quel ordre.
			</p>
			<ul className="m-0 grid list-none gap-2 p-0">
				{groups.map((routed) => {
					const label = `${kindName(routed.group.kind)} · ${SCOPE_NAMES[routed.scope].toLowerCase()}`
					return (
						<li key={label}>
							<label className="flex flex-wrap items-center gap-2">
								<span className="min-w-[200px]">{label}</span>
								<select
									aria-label={`Stratégie ${label}`}
									value={routed.group.strategy}
									disabled={busy}
									onChange={(event) =>
										onStrategy(routed, event.target.value as RoutingStrategy)
									}
									className="h-8 rounded-sm border bg-card px-2 text-[13px] text-foreground focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring"
								>
									{STRATEGIES.map((strategy) => (
										<option key={strategy.value} value={strategy.value}>
											{strategy.label}
										</option>
									))}
								</select>
							</label>
						</li>
					)
				})}
			</ul>
		</details>
	)
}
