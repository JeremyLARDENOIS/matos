import { FileText, LoaderCircle, X } from 'lucide-react'
import { useState } from 'react'
import {
	Dialog,
	DialogContent,
	DialogDescription,
	DialogTitle,
} from '#/components/ui/dialog'
import { isAudio, isImage, isVideo } from '#/domain/tasks/attachments'
import { useAttachmentBlobUrl } from '#/domain/tasks/hooks/use-attachment-blob'
import type {
	AttachmentDraft,
	MessageFile,
} from '#/domain/tasks/hooks/use-attachment-drafts'
import { AudioAttachment } from '#/domain/tasks/ui/audio-attachment'
import { FileIcon } from '#/domain/tasks/ui/file-icon'
import { PdfSheet } from '#/domain/tasks/ui/pdf-preview'
import { VideoAttachment } from '#/domain/tasks/ui/video-attachment'
import { cn } from '#/lib/utils'

const TILE =
	'relative grid place-items-center overflow-hidden rounded-xl border bg-secondary text-muted-foreground'

function DraftChip({
	draft,
	onRemove,
}: {
	draft: AttachmentDraft
	onRemove: (key: string) => void
}) {
	const failed = draft.status === 'failed'
	return (
		<li className="relative">
			<span
				className={cn(
					TILE,
					draft.preview ? 'size-14' : 'h-14 max-w-56 justify-start px-3',
					failed && 'border-signal-danger/60 bg-signal-danger-soft',
				)}
			>
				{draft.preview ? (
					<img
						src={draft.preview}
						alt={draft.name}
						className={cn(
							'size-full object-cover',
							draft.status !== 'ready' && 'opacity-50',
						)}
					/>
				) : (
					<span className="flex min-w-0 items-center gap-2.5 text-[13px]">
						<FileIcon mediaType={draft.mediaType} className="size-5 shrink-0" />
						<span className="truncate font-medium text-foreground">
							{draft.name}
						</span>
					</span>
				)}
				{draft.status === 'uploading' ? (
					<span className="absolute inset-0 grid place-items-center bg-card/50">
						<LoaderCircle
							aria-hidden="true"
							className="size-4 animate-spin text-foreground"
						/>
						<span className="sr-only">Envoi de {draft.name}…</span>
					</span>
				) : null}
			</span>
			<button
				type="button"
				aria-label={`Retirer ${draft.name}`}
				onClick={() => onRemove(draft.key)}
				className="absolute -top-1.5 -right-1.5 grid size-5 cursor-pointer place-items-center rounded-full border bg-card text-muted-foreground shadow-sm hover:text-foreground focus-visible:outline-2 focus-visible:outline-ring"
			>
				<X aria-hidden="true" className="size-3" />
			</button>
		</li>
	)
}

export function DraftChips({
	drafts,
	notice,
	onRemove,
}: {
	drafts: ReadonlyArray<AttachmentDraft>
	notice?: string | null
	onRemove: (key: string) => void
}) {
	if (drafts.length === 0 && !notice) return null
	const failures = drafts.filter((draft) => draft.status === 'failed')
	return (
		<div className="mb-3 grid gap-1.5">
			{drafts.length > 0 ? (
				<ul
					aria-label="Pièces jointes"
					className="m-0 flex list-none flex-wrap gap-2.5 p-0 pt-1.5"
				>
					{drafts.map((draft) => (
						<DraftChip key={draft.key} draft={draft} onRemove={onRemove} />
					))}
				</ul>
			) : null}
			{failures.map((draft) => (
				<p
					key={draft.key}
					role="alert"
					className="m-0 text-[13px] text-signal-danger"
				>
					{draft.name} : {draft.message}
				</p>
			))}
			{notice ? (
				<p role="alert" className="m-0 text-[13px] text-signal-danger">
					{notice}
				</p>
			) : null}
		</div>
	)
}

function ImageAttachment({ attachment }: { attachment: MessageFile }) {
	const blob = useAttachmentBlobUrl(attachment.id, true)
	const [open, setOpen] = useState(false)
	return (
		<>
			<button
				type="button"
				aria-label={`Agrandir ${attachment.name}`}
				disabled={blob.status !== 'ready'}
				onClick={() => setOpen(true)}
				className={cn(
					TILE,
					'size-20 cursor-zoom-in focus-visible:outline-2 focus-visible:outline-ring',
				)}
			>
				{blob.status === 'ready' ? (
					<img
						src={blob.url}
						alt={attachment.name}
						className="size-full object-cover"
					/>
				) : blob.status === 'loading' ? (
					<LoaderCircle aria-hidden="true" className="size-4 animate-spin" />
				) : (
					<span className="px-1 text-center text-[11px]">Indisponible</span>
				)}
			</button>
			<Dialog open={open} onOpenChange={setOpen}>
				<DialogContent className="w-auto max-w-[min(92vw,960px)] items-center">
					<DialogTitle className="max-w-full truncate pr-8">
						{attachment.name}
					</DialogTitle>
					<DialogDescription className="sr-only">
						Aperçu de la pièce jointe
					</DialogDescription>
					{blob.status === 'ready' ? (
						<img
							src={blob.url}
							alt=""
							className="max-h-[78vh] max-w-full rounded-md object-contain"
						/>
					) : null}
				</DialogContent>
			</Dialog>
		</>
	)
}

function PdfAttachment({
	attachment,
	opened,
	onOpen,
}: {
	attachment: MessageFile
	opened: boolean
	onOpen: (file: MessageFile) => void
}) {
	return (
		<button
			type="button"
			aria-label={`Ouvrir ${attachment.name}`}
			aria-expanded={opened}
			onClick={() => onOpen(attachment)}
			className="flex h-14 max-w-56 cursor-pointer items-center gap-2.5 rounded-xl border bg-secondary pr-3.5 pl-3 text-left text-[13px] hover:bg-secondary/70 focus-visible:outline-2 focus-visible:outline-ring"
		>
			<FileText
				aria-hidden="true"
				className="size-5 shrink-0 text-muted-foreground"
			/>
			<span className="truncate font-medium">{attachment.name}</span>
		</button>
	)
}

/** Où s'ouvrent les PDF d'une page qui a son propre aperçu. */
export interface PdfOpener {
	openId: string | undefined
	open: (file: MessageFile) => void
}

export function MessageAttachments({
	attachments,
	end = false,
	pdf,
}: {
	attachments: ReadonlyArray<MessageFile> | undefined
	end?: boolean
	/** Absent : chaque PDF s'ouvre par-dessus la page. */
	pdf?: PdfOpener
}) {
	const [sheet, setSheet] = useState<MessageFile | null>(null)
	if (!attachments || attachments.length === 0) return null
	return (
		<>
			<ul
				aria-label="Pièces jointes"
				className={cn(
					'm-0 mt-1 mb-1 flex max-w-full list-none flex-wrap gap-2 p-0',
					end && 'justify-end',
				)}
			>
				{attachments.map((attachment) => (
					<li
						key={attachment.id}
						className={cn(
							!isImage(attachment.media_type) && 'flex w-full',
							end && 'justify-end',
						)}
					>
						{isImage(attachment.media_type) ? (
							<ImageAttachment attachment={attachment} />
						) : isAudio(attachment.media_type) ? (
							<AudioAttachment attachment={attachment} />
						) : isVideo(attachment.media_type) ? (
							<VideoAttachment attachment={attachment} />
						) : (
							<PdfAttachment
								attachment={attachment}
								opened={(pdf ? pdf.openId : sheet?.id) === attachment.id}
								onOpen={pdf?.open ?? setSheet}
							/>
						)}
					</li>
				))}
			</ul>
			{pdf ? null : <PdfSheet file={sheet} onClose={() => setSheet(null)} />}
		</>
	)
}
