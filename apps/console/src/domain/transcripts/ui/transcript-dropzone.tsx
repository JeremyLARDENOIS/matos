import { FileText, FileUp, X } from 'lucide-react'
import type { ChangeEvent, DragEvent } from 'react'
import { Button } from '#/components/ui/button'
import { ACCEPTED_FILE_EXTENSIONS } from '#/domain/transcripts/transcript-import'
import { cn } from '#/lib/utils'

export interface ImportedFile {
	name: string
	note: string
}

export interface Pending {
	label: string
	fileName: string
}

export interface Waiting {
	fileName: string
	action: string
}

interface DropHandlers {
	onDragEnter: (event: DragEvent<HTMLElement>) => void
	onDragOver: (event: DragEvent<HTMLElement>) => void
	onDragLeave: (event: DragEvent<HTMLElement>) => void
	onDrop: (event: DragEvent<HTMLElement>) => void
}

interface Props {
	imported: ImportedFile | null
	error: string | null
	isDragging: boolean
	disabled: boolean
	pending: Pending | null
	waiting: Waiting | null
	dropHandlers: DropHandlers
	onFileSelected: (file: File) => void
	onStart: () => void
	onRemove: () => void
	onCancel: () => void
}

export function TranscriptDropzone({
	imported,
	error,
	isDragging,
	disabled,
	pending,
	waiting,
	dropHandlers,
	onFileSelected,
	onStart,
	onRemove,
	onCancel,
}: Props) {
	const handleChange = (event: ChangeEvent<HTMLInputElement>) => {
		const file = event.target.files?.[0]
		if (file) onFileSelected(file)
		event.target.value = ''
	}

	return (
		<div className="flex flex-col gap-2">
			<input
				id="transcript-file"
				type="file"
				className="peer sr-only"
				accept={ACCEPTED_FILE_EXTENSIONS.join(',')}
				onChange={handleChange}
				disabled={disabled || pending !== null}
			/>
			<label
				htmlFor="transcript-file"
				{...dropHandlers}
				className={cn(
					'flex cursor-pointer flex-col items-center gap-1.5 rounded-lg border border-dashed border-input bg-card px-4 py-5 text-center transition-colors duration-150 hover:bg-accent peer-focus-visible:outline-2 peer-focus-visible:outline-offset-2 peer-focus-visible:outline-ring peer-disabled:pointer-events-none peer-disabled:opacity-50',
					isDragging && 'border-signal-running bg-signal-running-soft',
				)}
			>
				<FileUp aria-hidden="true" className="size-5 text-muted-foreground" />
				<span className="text-[13px] font-medium">
					Glisse un fichier ici, ou clique pour en choisir un
				</span>
				<span className="text-xs text-muted-foreground">
					Texte : .txt, .md, .vtt ou .srt, 5 Mo au plus.
				</span>
				<span className="text-xs text-muted-foreground">
					PDF : lu puis jeté, jamais conservé, 25 Mo au plus.
				</span>
				<span className="text-xs text-muted-foreground">
					Audio : .mp3, .m4a, .wav, .webm, .ogg ou .aac, transcrit puis jeté,
					jamais conservé, 25 Mo au plus.
				</span>
			</label>
			{pending ? (
				<output className="flex items-center justify-between gap-2 rounded-md border bg-signal-running-soft px-3 py-1.5 text-xs">
					<span className="flex min-w-0 items-center gap-2">
						<span
							aria-hidden="true"
							className="size-2 shrink-0 rounded-full bg-signal-running motion-safe:animate-signal"
						/>
						<span className="shrink-0 font-medium">{pending.label}</span>
						<span className="truncate text-muted-foreground">
							{pending.fileName}
						</span>
					</span>
					<Button type="button" size="sm" variant="ghost" onClick={onCancel}>
						Annuler
					</Button>
				</output>
			) : null}
			{waiting && !pending ? (
				<div className="flex flex-wrap items-center justify-between gap-2 rounded-md border bg-card px-3 py-1.5 text-xs">
					<span className="flex min-w-0 items-center gap-2">
						<FileText
							aria-hidden="true"
							className="size-3.5 shrink-0 text-muted-foreground"
						/>
						<span className="truncate font-medium">{waiting.fileName}</span>
					</span>
					<span className="flex items-center gap-1.5">
						<Button
							type="button"
							size="sm"
							variant="ghost"
							disabled={disabled}
							onClick={onRemove}
						>
							<X aria-hidden="true" className="size-3.5" />
							Retirer
						</Button>
						<Button
							type="button"
							size="sm"
							disabled={disabled}
							onClick={onStart}
						>
							{waiting.action}
						</Button>
					</span>
				</div>
			) : null}
			{error ? (
				<p role="alert" className="m-0 text-xs text-signal-danger">
					{error}
				</p>
			) : null}
			{imported ? (
				<div className="flex items-center justify-between gap-2 rounded-md border bg-muted/40 px-3 py-1.5 text-xs">
					<span className="flex min-w-0 items-center gap-2">
						<FileText
							aria-hidden="true"
							className="size-3.5 shrink-0 text-muted-foreground"
						/>
						<span className="flex min-w-0 flex-wrap gap-x-2">
							<span className="max-w-full truncate font-medium">
								{imported.name}
							</span>
							<span className="min-w-0 text-muted-foreground">
								{imported.note}
							</span>
						</span>
					</span>
					<Button
						type="button"
						size="sm"
						variant="ghost"
						disabled={disabled}
						onClick={onRemove}
					>
						<X aria-hidden="true" className="size-3.5" />
						Retirer
					</Button>
				</div>
			) : null}
		</div>
	)
}
