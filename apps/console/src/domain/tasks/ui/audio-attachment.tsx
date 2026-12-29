import { LoaderCircle, Pause, Play } from 'lucide-react'
import { useRef, useState } from 'react'
import { useAttachmentBlobUrl } from '#/domain/tasks/hooks/use-attachment-blob'
import type { MessageFile } from '#/domain/tasks/hooks/use-attachment-drafts'
import { formatClock } from '#/lib/format'

const known = (duration: number) => (Number.isFinite(duration) ? duration : 0)

function Position({
	name,
	time,
	duration,
	onSeek,
}: {
	name: string
	time: number
	duration: number
	onSeek: (time: number) => void
}) {
	const share = duration > 0 ? Math.min(time / duration, 1) : 0
	return (
		<span className="relative flex h-3 items-center">
			<input
				type="range"
				aria-label={`Position dans ${name}`}
				aria-valuetext={`${formatClock(time)} sur ${formatClock(duration)}`}
				min={0}
				max={duration}
				step="any"
				value={Math.min(time, duration)}
				disabled={duration === 0}
				onChange={(event) => onSeek(Number(event.target.value))}
				className="peer absolute inset-0 m-0 size-full cursor-pointer opacity-0 disabled:cursor-default"
			/>
			<span
				aria-hidden="true"
				className="pointer-events-none h-1 w-full overflow-hidden rounded-full bg-input/60 outline-offset-4 peer-focus-visible:outline-2 peer-focus-visible:outline-ring"
			>
				<span
					className="block h-full rounded-full bg-primary"
					style={{ width: `${share * 100}%` }}
				/>
			</span>
		</span>
	)
}

export function AudioAttachment({ attachment }: { attachment: MessageFile }) {
	const { id, name } = attachment
	const [asked, setAsked] = useState(false)
	const [unplayable, setUnplayable] = useState(false)
	const [playing, setPlaying] = useState(false)
	const [time, setTime] = useState(0)
	const [duration, setDuration] = useState(0)
	const audio = useRef<HTMLAudioElement>(null)
	const blob = useAttachmentBlobUrl(id, asked)

	const failed = unplayable || (asked && blob.status === 'failed')
	const loading = asked && blob.status === 'loading'

	const toggle = () => {
		const player = audio.current
		if (!player) return setAsked(true)
		if (playing) player.pause()
		else player.play().catch(() => setPlaying(false))
	}

	const seek = (next: number) => {
		if (audio.current) audio.current.currentTime = next
		setTime(next)
	}

	return (
		<div className="flex h-14 w-80 max-w-full items-center gap-3 rounded-xl border bg-secondary pr-3.5 pl-2.5 text-[13px]">
			<button
				type="button"
				aria-label={playing ? `Mettre en pause ${name}` : `Écouter ${name}`}
				aria-busy={loading}
				disabled={loading || failed}
				onClick={toggle}
				className="grid size-9 shrink-0 cursor-pointer place-items-center rounded-full bg-primary text-primary-foreground hover:bg-primary/90 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring disabled:cursor-default disabled:opacity-60"
			>
				{loading ? (
					<LoaderCircle aria-hidden="true" className="size-4 animate-spin" />
				) : playing ? (
					<Pause aria-hidden="true" className="size-4 fill-current" />
				) : (
					<Play aria-hidden="true" className="size-4 fill-current pl-px" />
				)}
			</button>
			<span className="grid min-w-0 flex-1 gap-0.5">
				<span className="flex items-baseline gap-2">
					<span className="min-w-0 flex-1 truncate font-medium" title={name}>
						{name}
					</span>
					{duration > 0 || time > 0 ? (
						<span className="figures shrink-0 text-[12px] text-muted-foreground">
							{formatClock(time)}
							{duration > 0 ? ` / ${formatClock(duration)}` : null}
						</span>
					) : null}
				</span>
				{failed ? (
					<span role="alert" className="text-[12px] text-signal-danger">
						Impossible de lire cet audio.
					</span>
				) : (
					<Position name={name} time={time} duration={duration} onSeek={seek} />
				)}
			</span>
			{blob.status === 'ready' ? (
				// biome-ignore lint/a11y/useMediaCaption: un fichier joint n'a pas de sous-titres
				<audio
					ref={audio}
					src={blob.url}
					autoPlay
					onPlay={() => setPlaying(true)}
					onPause={() => setPlaying(false)}
					onTimeUpdate={(event) => setTime(event.currentTarget.currentTime)}
					onDurationChange={(event) =>
						setDuration(known(event.currentTarget.duration))
					}
					onError={() => setUnplayable(true)}
				/>
			) : null}
		</div>
	)
}
