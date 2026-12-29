import type { TaskStatus } from '#/domain/tasks/model'
import { cn } from '#/lib/utils'

/** Ce que le rond montre : le statut de la carte, ou l'état du dernier run. */
export type IconStatus = TaskStatus | 'queued' | 'failed' | 'stopped'

const TONE: Record<IconStatus, string> = {
	queued: 'text-muted-foreground',
	failed: 'text-signal-danger',
	stopped: 'text-signal-attention-ink',
	todo: 'text-signal-attention-ink',
	progress: 'text-primary',
	done: 'text-signal-success',
	cancelled: 'text-faint',
	backlog: 'text-faint',
}

const RING = {
	cx: 8,
	cy: 8,
	r: 6,
	fill: 'none',
	strokeWidth: 1.6,
	className: 'stroke-current',
} as const

function Glyph({ status }: { status: IconStatus }) {
	switch (status) {
		case 'queued':
			return (
				<>
					<circle {...RING} className="stroke-border" />
					<path
						d="M8 2a6 6 0 0 1 6 6"
						fill="none"
						strokeWidth="1.8"
						strokeLinecap="round"
						className="origin-center animate-spin stroke-current [animation-duration:2.4s]"
					/>
				</>
			)
		case 'failed':
			return (
				<>
					<circle {...RING} />
					<path
						d="M8 4.8v3.8M8 10.9v.1"
						fill="none"
						strokeWidth="1.8"
						strokeLinecap="round"
						className="stroke-current"
					/>
				</>
			)
		case 'stopped':
			return (
				<>
					<circle {...RING} />
					<rect
						x="5.6"
						y="5.6"
						width="4.8"
						height="4.8"
						rx="1"
						className="fill-current"
					/>
				</>
			)
		case 'todo':
			return <circle {...RING} />
		case 'progress':
			return (
				<>
					<circle {...RING} className="stroke-border" />
					<path
						d="M8 2a6 6 0 0 1 6 6"
						fill="none"
						strokeWidth="1.8"
						strokeLinecap="round"
						className="origin-center animate-spin stroke-current [animation-duration:1.1s]"
					/>
				</>
			)
		case 'done':
			return (
				<>
					<circle {...RING} />
					<path
						d="M5.2 8.2l2 2 3.6-4.2"
						fill="none"
						strokeWidth="1.6"
						strokeLinecap="round"
						strokeLinejoin="round"
						className="stroke-current"
					/>
				</>
			)
		case 'cancelled':
			return (
				<>
					<circle {...RING} />
					<path
						d="M5.8 5.8l4.4 4.4M10.2 5.8l-4.4 4.4"
						strokeWidth="1.5"
						strokeLinecap="round"
						className="stroke-current"
					/>
				</>
			)
		case 'backlog':
			return <circle {...RING} strokeDasharray="2.4 2.2" />
	}
}

interface Props {
	status: IconStatus
	className?: string
}

export function StatusIcon({ status, className }: Props) {
	return (
		<svg
			viewBox="0 0 16 16"
			aria-hidden="true"
			className={cn('size-3.5 shrink-0', TONE[status], className)}
		>
			<Glyph status={status} />
		</svg>
	)
}

const PILL: Record<IconStatus, { label: string; tone: string }> = {
	backlog: {
		label: 'À valider',
		tone: 'bg-signal-attention-soft text-signal-attention-ink',
	},
	todo: { label: 'À faire', tone: 'bg-secondary text-muted-foreground' },
	progress: { label: 'En cours', tone: 'bg-signal-running-soft text-link' },
	queued: { label: 'En file', tone: 'bg-signal-running-soft text-link' },
	done: {
		label: 'Terminée',
		tone: 'bg-signal-success-soft text-signal-success',
	},
	failed: {
		label: 'En échec',
		tone: 'bg-signal-danger-soft text-signal-danger',
	},
	stopped: { label: 'Arrêtée', tone: 'bg-secondary text-muted-foreground' },
	cancelled: { label: 'Rejetée', tone: 'bg-secondary text-muted-foreground' },
}

/** Le statut d'une tâche en toutes lettres, dans une pastille. */
export function StatusPill({ status }: { status: IconStatus }) {
	const { label, tone } = PILL[status]
	return (
		<span
			className={cn(
				'rounded-full px-2 py-0.5 font-sans text-xs font-semibold',
				tone,
			)}
		>
			{label}
		</span>
	)
}
