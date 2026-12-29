import { Link, type LinkProps } from '@tanstack/react-router'
import { ChevronRight } from 'lucide-react'
import type { ReactNode } from 'react'
import { cn } from '#/lib/utils'

interface GroupProps {
	id: string
	title: string
	children: ReactNode
}

/** Groupe de réglages à la manière des Réglages Apple : intitulé gris, carte de lignes. */
export function SettingsGroup({ id, title, children }: GroupProps) {
	return (
		<section aria-labelledby={id}>
			<h2
				id={id}
				className="m-0 mb-2.5 ml-1 text-[13px] font-semibold text-muted-foreground"
			>
				{title}
			</h2>
			<div className="squircle divide-y divide-hairline overflow-hidden rounded-xl border bg-card">
				{children}
			</div>
		</section>
	)
}

interface RowProps {
	label: string
	help?: ReactNode
	value?: ReactNode
	mono?: boolean
	/** La ligne entière mène à cette page. */
	link?: LinkProps
	/** Le contrôle à droite (champ, interrupteur). */
	control?: ReactNode
	/** Sous la ligne : erreur ou précision. */
	footer?: ReactNode
}

const LINE = 'flex min-h-12 items-center gap-4 px-[18px] py-2.5'

export function SettingsRow({
	label,
	help,
	value,
	mono,
	link,
	control,
	footer,
}: RowProps) {
	const body = (
		<>
			<span className="min-w-0 flex-1">
				<span className="block text-[14.5px]">{label}</span>
				{help ? (
					<span className="mt-0.5 block text-[12.5px] text-muted-foreground">
						{help}
					</span>
				) : null}
			</span>
			{value !== undefined ? (
				<span
					className={cn(
						'min-w-0 text-right text-[14px] break-words text-foreground/80',
						mono && 'font-mono text-[13px]',
					)}
				>
					{value}
				</span>
			) : null}
			{control}
			{link ? (
				<ChevronRight
					aria-hidden="true"
					className="size-3.5 shrink-0 text-faint"
				/>
			) : null}
		</>
	)
	if (link)
		return (
			<Link
				{...link}
				className={cn(
					LINE,
					'hover:bg-secondary/60 focus-visible:outline-2 focus-visible:outline-offset-[-2px] focus-visible:outline-ring',
				)}
			>
				{body}
			</Link>
		)
	return (
		<div>
			<div className={LINE}>{body}</div>
			{footer ? <div className="px-[18px] pb-3">{footer}</div> : null}
		</div>
	)
}
