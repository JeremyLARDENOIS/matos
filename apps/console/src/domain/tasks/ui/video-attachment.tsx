import { LoaderCircle, Play } from 'lucide-react'
import { useState } from 'react'
import { useAttachmentBlobUrl } from '#/domain/tasks/hooks/use-attachment-blob'
import type { MessageFile } from '#/domain/tasks/hooks/use-attachment-drafts'
import { FileIcon } from '#/domain/tasks/ui/file-icon'

function Screen({
	name,
	loading,
	onPlay,
}: {
	name: string
	loading: boolean
	onPlay: () => void
}) {
	return (
		<button
			type="button"
			aria-label={`Lire ${name}`}
			aria-busy={loading}
			disabled={loading}
			onClick={onPlay}
			className="group grid size-full cursor-pointer place-items-center focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-ring disabled:cursor-default"
		>
			<span className="grid size-12 place-items-center rounded-full bg-primary text-primary-foreground group-enabled:group-hover:bg-primary/90">
				{loading ? (
					<LoaderCircle aria-hidden="true" className="size-5 animate-spin" />
				) : (
					<Play aria-hidden="true" className="size-5 fill-current pl-px" />
				)}
			</span>
		</button>
	)
}

export function VideoAttachment({ attachment }: { attachment: MessageFile }) {
	const { id, name, media_type } = attachment
	const [asked, setAsked] = useState(false)
	const [unplayable, setUnplayable] = useState(false)
	const blob = useAttachmentBlobUrl(id, asked)
	const failed = unplayable || (asked && blob.status === 'failed')

	return (
		<div className="w-96 max-w-full overflow-hidden rounded-xl border bg-secondary text-[13px]">
			<div className="aspect-video bg-black">
				{failed ? (
					<p
						role="alert"
						className="m-0 grid size-full place-items-center px-4 text-center text-white"
					>
						Impossible de lire cette vidéo.
					</p>
				) : blob.status === 'ready' ? (
					// biome-ignore lint/a11y/useMediaCaption: un fichier joint n'a pas de sous-titres
					<video
						src={blob.url}
						aria-label={name}
						controls
						autoPlay
						playsInline
						onError={() => setUnplayable(true)}
						className="size-full object-contain"
					/>
				) : (
					<Screen name={name} loading={asked} onPlay={() => setAsked(true)} />
				)}
			</div>
			<p className="m-0 flex items-center gap-2.5 px-3 py-2">
				<FileIcon
					mediaType={media_type}
					className="size-4 shrink-0 text-muted-foreground"
				/>
				<span className="truncate font-medium" title={name}>
					{name}
				</span>
			</p>
		</div>
	)
}
