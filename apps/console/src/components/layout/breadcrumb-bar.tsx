import { Link } from '@tanstack/react-router'
import type { Crumb } from '#/components/layout/breadcrumbs'
import { cn } from '#/lib/utils'

interface Props {
	crumbs: ReadonlyArray<Crumb>
	className?: string
}

const FOCUS =
	'focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring'

/** Fil d'Ariane discret des pages imbriquées ; absent sur une page de premier niveau. */
export function BreadcrumbBar({ crumbs, className }: Props) {
	if (crumbs.length < 2) return null
	return (
		<nav
			aria-label="Fil d'Ariane"
			className={cn(
				'mx-auto w-full max-w-[1120px] px-5 pt-4 md:px-8',
				className,
			)}
		>
			<ol className="m-0 flex min-w-0 list-none flex-wrap items-center gap-x-1.5 gap-y-1 p-0 text-[13px] text-muted-foreground md:flex-nowrap md:overflow-hidden md:whitespace-nowrap">
				{crumbs.map((crumb, index) => {
					const last = index === crumbs.length - 1
					return (
						<li
							key={crumb.to ?? crumb.label}
							className={cn(
								'flex items-center gap-1.5',
								last ? 'min-w-0' : 'shrink-0',
							)}
						>
							{index > 0 ? (
								<span aria-hidden="true" className="text-faint">
									/
								</span>
							) : null}
							{crumb.to && !last ? (
								<Link
									to={crumb.to}
									className={cn(
										'truncate rounded-sm hover:text-foreground',
										FOCUS,
									)}
								>
									{crumb.label}
								</Link>
							) : (
								<span
									aria-current={last ? 'page' : undefined}
									className="truncate text-foreground"
								>
									{crumb.label}
								</span>
							)}
						</li>
					)
				})}
			</ol>
		</nav>
	)
}
