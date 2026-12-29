import type { ReactNode } from 'react'

export interface Indicator {
	label: string
	value: ReactNode
	sub?: ReactNode
}

interface Props {
	items: ReadonlyArray<Indicator>
}

/** Chiffres clés à plat : libellé gris, valeur de 32 px, précision grise. */
export function Indicators({ items }: Props) {
	return (
		<dl className="m-0 mt-6 grid grid-cols-[repeat(auto-fit,minmax(170px,1fr))] gap-5">
			{items.map((item) => (
				<div key={item.label} className="flex min-w-0 flex-col">
					<dt className="text-[13px] text-muted-foreground">{item.label}</dt>
					<dd className="figures m-0 mt-1.5 text-[32px] leading-tight font-semibold tracking-[-0.04em]">
						{item.value}
					</dd>
					{item.sub ? (
						<dd className="m-0 mt-0.5 text-[13px] text-muted-foreground">
							{item.sub}
						</dd>
					) : null}
				</div>
			))}
		</dl>
	)
}
