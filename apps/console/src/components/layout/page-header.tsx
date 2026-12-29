import type { ReactNode } from 'react'

interface Props {
	title: ReactNode
	/** Phrase grise sous le titre. */
	description?: ReactNode
	actions?: ReactNode
	/** Lien de retour, seul sur sa ligne au-dessus du titre. */
	leading?: ReactNode
	meta?: ReactNode
}

/** Titre de page Studio : h1 de 34 px, phrase grise dessous, actions à droite. */
export function PageHeader({
	title,
	description,
	actions,
	leading,
	meta,
}: Props) {
	return (
		<header className="mb-6 flex flex-wrap items-start gap-x-4 gap-y-3">
			{leading ? <div className="w-full">{leading}</div> : null}
			<div className="min-w-0 flex-1">
				<div className="flex flex-wrap items-center gap-x-3 gap-y-2">
					<h1 className="m-0 text-page-title">{title}</h1>
					{meta}
				</div>
				{description ? (
					<p className="m-0 mt-1 text-[14px] text-muted-foreground">
						{description}
					</p>
				) : null}
			</div>
			{actions ? (
				<div className="flex flex-wrap items-center gap-2 md:pt-1">
					{actions}
				</div>
			) : null}
		</header>
	)
}
