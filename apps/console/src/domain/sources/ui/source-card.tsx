import { Link } from '@tanstack/react-router'
import { Webhook } from 'lucide-react'
import { PixelCrab } from '#/components/brand/pixel-crab'
import type { Source } from '#/domain/sources/model'
import { Sw } from '#/domain/sources/ui/kit'
import { cn } from '#/lib/utils'

interface Props {
	source: Source
	agent: { name: string; hue: number } | undefined
	projectName: string | undefined
	busy: boolean
	onToggle: (source: Source, enabled: boolean) => void
}

function stateOf(source: Source) {
	if (source.archived)
		return { label: 'Archivée', ink: 'text-muted-foreground', dot: 'bg-faint' }
	if (source.enabled)
		return {
			label: 'Active',
			ink: 'text-signal-success',
			dot: 'bg-signal-success',
		}
	return {
		label: 'En pause',
		ink: 'text-signal-attention-ink',
		dot: 'bg-signal-attention',
	}
}

export function SourceCard({
	source,
	agent,
	projectName,
	busy,
	onToggle,
}: Props) {
	const state = stateOf(source)
	return (
		<article className="squircle relative flex min-w-0 flex-col gap-3.5 rounded-xl border bg-card p-4 transition-colors duration-150 outline-ring hover:border-input/60 has-[a:focus-visible]:outline-2 has-[a:focus-visible]:outline-offset-2">
			<div className="flex items-start gap-3">
				<span
					aria-hidden="true"
					className="squircle grid size-10 shrink-0 place-items-center rounded-lg bg-tile text-foreground"
				>
					<Webhook className="size-[19px]" strokeWidth={1.7} />
				</span>
				<div className="min-w-0 flex-1">
					<h3 className="m-0 text-[15px] font-semibold">
						<Link
							to="/sources/$sourceId/{-$tab}"
							params={{ sourceId: source.id }}
							className="text-foreground outline-none after:absolute after:inset-0 after:rounded-xl after:content-['']"
						>
							{source.name}
						</Link>
					</h3>
					<p className="m-0 mt-0.5 truncate text-[12.5px] text-muted-foreground">
						{source.description
							? `Webhook entrant · ${source.description}`
							: 'Webhook entrant'}
					</p>
				</div>
				<span className="relative z-10 flex items-center gap-2.5">
					<span
						className={cn(
							'inline-flex items-center gap-1.5 text-[12px]',
							state.ink,
						)}
					>
						<span
							aria-hidden="true"
							className={cn('size-1.5 rounded-full', state.dot)}
						/>
						{state.label}
					</span>
					{source.archived ? null : (
						<Sw
							aria-label={`Activer ${source.name}`}
							checked={source.enabled}
							disabled={busy}
							onCheckedChange={(checked) => onToggle(source, checked)}
						/>
					)}
				</span>
			</div>
			<span className="rounded-sm bg-background px-2.5 py-2 font-mono text-[12px] text-foreground/80 [overflow-wrap:anywhere]">
				{source.slug}
			</span>
			<div className="flex min-w-0 flex-wrap items-center gap-2 text-[13px]">
				{agent ? (
					<>
						<PixelCrab hue={agent.hue} />
						<span className="truncate">{agent.name}</span>
					</>
				) : source.default_agent_id ? (
					<span className="text-muted-foreground">Agent inconnu</span>
				) : (
					<span className="text-signal-attention-ink">Aucun agent</span>
				)}
				{projectName ? (
					<span className="truncate text-muted-foreground">
						· {projectName}
					</span>
				) : null}
				<span className="ml-auto text-muted-foreground tabular-nums">
					{source.events_last_24h} évén. · 24 h
				</span>
			</div>
		</article>
	)
}
