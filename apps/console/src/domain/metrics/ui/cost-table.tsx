import { ChevronRight } from 'lucide-react'
import { Fragment, useState } from 'react'
import { PixelCrab } from '#/components/brand/pixel-crab'
import {
	formatCost,
	formatCount,
	formatTokens,
} from '#/domain/dashboard/format'
import type { CostRow, Figures } from '#/domain/metrics/rows'
import { useMoney } from '#/domain/organization/hooks/use-money'
import type { Money } from '#/lib/format'
import { cn } from '#/lib/utils'

export type CostColumn = 'runs' | 'tokens' | 'input' | 'output' | 'cost'

/** Pastille devant le nom : crabe d'agent, initiale de projet ou de modèle, initiales d'une personne. */
export type RowKind = 'project' | 'agent' | 'model' | 'person'

interface Props {
	/** En-tête de la première colonne. */
	subject: string
	kind: RowKind
	columns: ReadonlyArray<CostColumn>
	rows: ReadonlyArray<CostRow>
	total: Figures
	runs?: number
}

const HEADS: Record<CostColumn, string> = {
	runs: 'Exécutions',
	tokens: 'Jetons',
	input: 'Entrée',
	output: 'Sortie',
	cost: 'Coût',
}

const NUMERIC = 'figures px-2 text-right tabular-nums'

function value(
	column: CostColumn,
	figures: Figures,
	money: Money,
	runs?: number,
): string {
	switch (column) {
		case 'runs':
			return runs === undefined ? '' : formatCount(runs)
		case 'tokens':
			return formatTokens(figures.input_tokens + figures.output_tokens)
		case 'input':
			return formatTokens(figures.input_tokens)
		case 'output':
			return formatTokens(figures.output_tokens)
		case 'cost':
			return formatCost(figures.cost_micros, money)
	}
}

export function initialsOf(name: string): string {
	const words = (name.split('@')[0] ?? name).split(/[\s._-]+/).filter(Boolean)
	const letters =
		words.length > 1
			? `${words[0]?.[0] ?? ''}${words[1]?.[0] ?? ''}`
			: (words[0] ?? name).slice(0, 2)
	return letters.toUpperCase()
}

function Leading({ kind, row }: { kind: RowKind; row: CostRow }) {
	if (kind === 'agent')
		return (
			<span
				aria-hidden="true"
				className="squircle flex size-7 shrink-0 items-center justify-center rounded-sm bg-tile"
			>
				<PixelCrab hue={row.hue ?? 0} />
			</span>
		)
	return (
		<span
			aria-hidden="true"
			className={cn(
				'flex size-7 shrink-0 items-center justify-center text-[11.5px] font-bold',
				kind === 'person'
					? 'rounded-full bg-secondary'
					: 'squircle rounded-sm bg-tile',
			)}
		>
			{kind === 'person'
				? initialsOf(row.label)
				: row.label.slice(0, 1).toUpperCase()}
		</span>
	)
}

function Name({ kind, row }: { kind: RowKind; row: CostRow }) {
	return (
		<span className="flex min-w-0 items-center gap-2.5">
			<Leading kind={kind} row={row} />
			<span className="min-w-0 text-left">
				<span
					className={cn(
						'block truncate font-medium',
						kind === 'model' && 'font-mono text-[12.5px]',
					)}
				>
					{row.label}
				</span>
				{row.sub ? (
					<span className="mt-px block text-xs font-normal text-muted-foreground">
						{row.sub}
					</span>
				) : null}
			</span>
		</span>
	)
}

export function CostTable({
	subject,
	kind,
	columns,
	rows,
	total,
	runs,
}: Props) {
	const money = useMoney()
	const [open, setOpen] = useState<ReadonlySet<string>>(new Set())
	const toggle = (key: string) =>
		setOpen((current) => {
			const next = new Set(current)
			if (!next.delete(key)) next.add(key)
			return next
		})
	const cells = (row: CostRow) =>
		columns.map((column) => (
			<td
				key={column}
				className={cn(
					NUMERIC,
					'border-b border-hairline py-2.5',
					column === 'cost' && 'font-semibold',
				)}
			>
				{value(column, row.figures, money, row.runs)}
			</td>
		))
	return (
		<div className="mt-5 overflow-x-auto">
			<table className="w-full min-w-[640px] border-collapse text-[13.5px]">
				<thead>
					<tr className="text-left text-[12.5px] text-muted-foreground">
						<th
							scope="col"
							className="border-b py-2.5 pr-2 font-medium whitespace-nowrap"
						>
							{subject}
						</th>
						{columns.map((column) => (
							<th
								key={column}
								scope="col"
								className="border-b px-2 py-2.5 text-right font-medium whitespace-nowrap"
							>
								{HEADS[column]}
							</th>
						))}
					</tr>
				</thead>
				<tbody>
					{rows.map((row) => {
						const expandable = row.details.length > 0
						const expanded = open.has(row.key)
						return (
							<Fragment key={row.key}>
								<tr>
									<th
										scope="row"
										className="border-b border-hairline py-2.5 pr-2 text-left font-normal"
									>
										{expandable ? (
											<button
												type="button"
												aria-expanded={expanded}
												onClick={() => toggle(row.key)}
												className="flex max-w-full items-center gap-1.5 rounded-sm focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring"
											>
												<ChevronRight
													aria-hidden="true"
													className={cn(
														'size-3.5 shrink-0 text-muted-foreground transition-transform motion-reduce:transition-none',
														expanded && 'rotate-90',
													)}
												/>
												<Name kind={kind} row={row} />
											</button>
										) : (
											<span className="flex pl-5">
												<Name kind={kind} row={row} />
											</span>
										)}
									</th>
									{cells(row)}
								</tr>
								{expanded
									? row.details.map((detail) => (
											<tr
												key={`${row.key}/${detail.key}`}
												className="bg-secondary/40 text-[13px] text-muted-foreground"
											>
												<td className="border-b border-hairline py-2.5 pr-2 pl-[58px]">
													{detail.label}
													{detail.sub ? (
														<span className="block text-xs">{detail.sub}</span>
													) : null}
												</td>
												{cells(detail)}
											</tr>
										))
									: null}
							</Fragment>
						)
					})}
				</tbody>
				<tfoot>
					<tr className="font-semibold">
						<th scope="row" className="py-2.5 pr-2 text-left">
							Total
						</th>
						{columns.map((column) => (
							<td key={column} className={cn(NUMERIC, 'py-2.5')}>
								{value(column, total, money, runs)}
							</td>
						))}
					</tr>
				</tfoot>
			</table>
		</div>
	)
}
