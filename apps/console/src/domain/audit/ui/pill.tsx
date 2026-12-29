import type { ReactNode } from 'react'
import type { SevTone } from '#/domain/audit/ui/sev'
import { cn } from '#/lib/utils'

const PILL_TONES: Record<SevTone, string> = {
	ok: 'bg-signal-success-soft text-signal-success',
	crit: 'bg-signal-danger-soft text-signal-danger-ink',
	warn: 'bg-signal-attention-soft text-signal-attention-ink',
	info: 'bg-signal-neutral-soft text-foreground',
	vio: 'bg-violet/12 text-violet',
}

interface Props {
	tone: SevTone
	children: ReactNode
	className?: string
}

/** Pastille de statut Studio : fond doux, encre du signal. */
export function Pill({ tone, children, className }: Props) {
	return (
		<span
			className={cn(
				'inline-block rounded-full px-2 py-0.5 text-center text-[11.5px] leading-4 font-semibold whitespace-nowrap',
				PILL_TONES[tone],
				className,
			)}
		>
			{children}
		</span>
	)
}
