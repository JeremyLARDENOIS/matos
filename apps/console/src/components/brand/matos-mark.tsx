import { cn } from '#/lib/utils'

interface Props {
	className?: string
}

/**
 * Un M en trois colonnes de tableau : la carte jaune, au milieu, attend une
 * décision humaine. Les montants suivent `currentColor`, la carte reste jaune.
 */
export function MatosMark({ className }: Props) {
	return (
		<svg
			viewBox="0 0 32 32"
			className={cn('size-8', className)}
			aria-hidden="true"
		>
			<rect x="2" y="4" width="8" height="24" rx="2.4" fill="currentColor" />
			<rect
				x="12"
				y="4"
				width="8"
				height="12"
				rx="2.4"
				fill="var(--crab-gold)"
			/>
			<rect x="22" y="4" width="8" height="24" rx="2.4" fill="currentColor" />
		</svg>
	)
}

interface WordmarkProps {
	className?: string
}

export function MatosWordmark({ className }: WordmarkProps) {
	return (
		<span
			className={cn(
				'text-[15px] font-bold tracking-[-0.01em] whitespace-nowrap',
				className,
			)}
		>
			Matos
		</span>
	)
}
