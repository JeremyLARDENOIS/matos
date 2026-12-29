import type { ReactNode } from 'react'
import { cn } from '#/lib/utils'

interface Props {
	title: ReactNode
	/** Phrase grise sur la même ligne que le titre. */
	description?: ReactNode
	actions?: ReactNode
	id?: string
	headingLevel?: 'h2' | 'h3'
	className?: string
}

/** Titre de section Studio : « Titre  Phrase grise. », actions à droite. */
export function SectionTitle({
	title,
	description,
	actions,
	id,
	headingLevel: Heading = 'h2',
	className,
}: Props) {
	return (
		<div
			className={cn(
				'mb-3 flex flex-wrap items-baseline gap-x-2.5 gap-y-2',
				className,
			)}
		>
			<Heading id={id} className="m-0 text-section-title">
				{title}
			</Heading>
			{description ? (
				<span className="min-w-0 flex-1 text-section-title font-normal tracking-[-0.02em] text-muted-foreground">
					{description}
				</span>
			) : (
				<span className="flex-1" />
			)}
			{actions ? (
				<div className="flex flex-wrap items-center gap-2 self-center">
					{actions}
				</div>
			) : null}
		</div>
	)
}
