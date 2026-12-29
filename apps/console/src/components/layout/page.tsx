import type { ReactNode } from 'react'
import { cn } from '#/lib/utils'

interface Props {
	children: ReactNode
	className?: string
}

/** Contenu d'une page : colonne centrée de 1120 px, marges aérées (maquette Studio). */
export function Page({ children, className }: Props) {
	return (
		<div
			className={cn(
				'mx-auto flex w-full max-w-[1120px] min-w-0 flex-col px-4 pt-5 pb-8 sm:px-5 sm:pt-6 sm:pb-10 md:px-8 md:pt-8',
				className,
			)}
		>
			{children}
		</div>
	)
}
