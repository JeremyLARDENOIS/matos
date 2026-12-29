import { Link, type LinkProps } from '@tanstack/react-router'
import { cn } from '#/lib/utils'

export interface TabLink {
	label: string
	link: LinkProps
	/** Marque l'onglet actif quand l'URL seule ne le désigne pas (onglet par défaut). */
	current?: boolean
}

interface Props {
	label: string
	tabs: ReadonlyArray<TabLink>
	variant?: 'underline' | 'segmented'
	className?: string
}

const NAV = {
	underline: 'mb-3.5 flex gap-0.5 overflow-x-auto border-b',
	segmented:
		'squircle inline-flex w-fit max-w-full gap-0.5 overflow-x-auto rounded-md bg-secondary p-0.5',
}

const TAB = {
	underline: cn(
		'-mb-px inline-block whitespace-nowrap border-b-2 border-transparent px-2.5 py-[7px] font-medium text-muted-foreground hover:text-foreground',
		'aria-[current=page]:border-primary aria-[current=page]:text-foreground',
		'focus-visible:outline-2 focus-visible:outline-offset-0 focus-visible:outline-ring',
	),
	segmented: cn(
		'squircle inline-flex min-h-[30px] items-center whitespace-nowrap rounded-sm px-3 text-[13px] font-medium text-foreground/80 transition-colors hover:text-foreground motion-reduce:transition-none',
		'aria-[current=page]:bg-card aria-[current=page]:font-semibold aria-[current=page]:text-foreground aria-[current=page]:shadow-raised',
		'focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-ring',
	),
}

/** Onglets portés par l'URL : chaque onglet est un lien, l'actif porte `aria-current="page"`. */
export function TabNav({
	label,
	tabs,
	variant = 'underline',
	className,
}: Props) {
	return (
		<nav aria-label={label} className={cn(NAV[variant], className)}>
			{tabs.map((tab) => (
				<Link
					key={tab.label}
					{...tab.link}
					{...(tab.current ? { 'aria-current': 'page' as const } : {})}
					className={TAB[variant]}
				>
					{tab.label}
				</Link>
			))}
		</nav>
	)
}
