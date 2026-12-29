import {
	formatCost,
	formatCount,
	formatTokens,
} from '#/domain/dashboard/format'
import { type Slice, slotColor } from '#/domain/metrics/charts'
import type { Figures } from '#/domain/metrics/rows'
import { useMoney } from '#/domain/organization/hooks/use-money'
import { formatPercent, type Money } from '#/lib/format'

interface Props {
	/** Ce que la barre répartit, au singulier et en minuscules. */
	subject: string
	slices: ReadonlyArray<Slice>
	total: Figures
	runs?: number
	/** Emplacement de couleur d'une part, par clé. */
	slotOf: (key: string) => number
}

const colorOf = (slice: Slice, slotOf: (key: string) => number) =>
	slice.other ? 'var(--chart-other)' : slotColor(slotOf(slice.key))

function summary(
	total: Figures,
	runs: number | undefined,
	money: Money,
): string {
	const parts = [
		formatCost(total.cost_micros, money),
		`${formatTokens(total.input_tokens + total.output_tokens)} jetons`,
	]
	if (runs !== undefined)
		parts.push(`${formatCount(runs)} ${runs > 1 ? 'exécutions' : 'exécution'}`)
	return parts.join(' · ')
}

/** Barre empilée « Coût par … » : une part par ligne, la légende porte les pourcentages. */
export function CostBar({ subject, slices, total, runs, slotOf }: Props) {
	const money = useMoney()
	return (
		<section
			aria-label="Répartition du coût"
			className="squircle mt-7 rounded-xl bg-tile px-4 py-4"
		>
			<div className="flex flex-wrap items-baseline justify-between gap-2">
				<h2 className="m-0 text-[15px] font-semibold">Coût par {subject}</h2>
				<span className="figures text-[13px] text-foreground/80">
					{summary(total, runs, money)}
				</span>
			</div>
			{slices.length === 0 ? (
				<p className="m-0 mt-3.5 text-[13px] text-muted-foreground">
					Aucun coût sur cette période.
				</p>
			) : (
				<>
					<div
						role="img"
						aria-label={`Coût réparti par ${subject} : ${slices
							.map((slice) => `${slice.label} ${formatPercent(slice.share)}`)
							.join(', ')}`}
						className="mt-3.5 flex h-3.5 gap-[3px]"
					>
						{slices.map((slice) => (
							<span
								key={slice.key}
								className="min-w-1.5 rounded-[4px]"
								style={{
									flexGrow: slice.value,
									flexBasis: 0,
									backgroundColor: colorOf(slice, slotOf),
								}}
							/>
						))}
					</div>
					<ul className="m-0 mt-3 flex list-none flex-wrap gap-x-5 gap-y-2 p-0 text-[13px] text-foreground/80">
						{slices.map((slice) => (
							<li
								key={slice.key}
								className="inline-flex items-center gap-[7px]"
							>
								<span
									aria-hidden="true"
									className="size-2.5 rounded-[3px]"
									style={{ backgroundColor: colorOf(slice, slotOf) }}
								/>
								{slice.label}
								<span className="figures text-muted-foreground">
									{formatPercent(slice.share)}
								</span>
							</li>
						))}
					</ul>
				</>
			)}
		</section>
	)
}
