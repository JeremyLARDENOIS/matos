import type { ReactNode } from 'react'
import { cn } from '#/lib/utils'

export type CardState = 'active' | 'pending' | 'off'

const STATE: Record<CardState, { ink: string; dot: string }> = {
	active: { ink: 'text-signal-success', dot: 'bg-signal-success' },
	pending: { ink: 'text-signal-attention-ink', dot: 'bg-signal-attention' },
	off: { ink: 'text-muted-foreground', dot: 'bg-faint' },
}

interface Props {
	icon: ReactNode
	title: string
	subtitle?: ReactNode
	state?: { tone: CardState; label: string } | undefined
	children: ReactNode
}

export function GithubCard({ icon, title, subtitle, state, children }: Props) {
	return (
		<section className="squircle min-w-0 rounded-xl border bg-card p-4">
			<div className="flex items-center gap-3">
				{icon}
				<div className="min-w-0 flex-1">
					<h2 className="m-0 text-[15px] font-semibold">{title}</h2>
					{subtitle ? (
						<div className="mt-0.5 text-[12.5px] text-muted-foreground">
							{subtitle}
						</div>
					) : null}
				</div>
				{state ? (
					<span
						className={cn(
							'inline-flex shrink-0 items-center gap-1.5 text-[12px]',
							STATE[state.tone].ink,
						)}
					>
						<span
							aria-hidden="true"
							className={cn('size-1.5 rounded-full', STATE[state.tone].dot)}
						/>
						{state.label}
					</span>
				) : null}
			</div>
			<div className="mt-3.5 grid gap-3 text-[14px]">{children}</div>
		</section>
	)
}

export function Chip({ children }: { children: ReactNode }) {
	return (
		<span className="squircle rounded-sm bg-tile px-2 py-1 font-mono text-[12px]">
			{children}
		</span>
	)
}
