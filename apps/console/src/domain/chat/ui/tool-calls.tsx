import { ChevronRight, Loader2 } from 'lucide-react'
import type { ToolView } from '#/domain/chat/chat-state'
import {
	documentRead,
	fileOf,
	READ_DOCUMENT,
	toolHeadline,
} from '#/domain/chat/tool-label'
import { isPdf } from '#/domain/tasks/attachments'
import type { MessageFile } from '#/domain/tasks/hooks/use-attachment-drafts'
import type { PdfOpener } from '#/domain/tasks/ui/attachment-chips'
import { FileIcon } from '#/domain/tasks/ui/file-icon'
import { formatCount } from '#/lib/format'
import { cn } from '#/lib/utils'

export interface DocumentPreview extends PdfOpener {
	files: ReadonlyArray<MessageFile>
}

interface Props {
	tools: ReadonlyArray<ToolView>
	preview: DocumentPreview
}

const DOCUMENT_CARD =
	'flex w-fit max-w-full items-center gap-3 rounded-lg border bg-card py-2 pr-4 pl-2 text-left'

function DocumentRow({
	tool,
	preview,
}: {
	tool: ToolView
	preview: DocumentPreview
}) {
	const file = fileOf(tool, preview.files)

	const { name, detail } = documentRead(tool)
	const content = (
		<>
			<span
				aria-hidden="true"
				className="grid size-9 shrink-0 place-items-center rounded-md bg-tile text-muted-foreground"
			>
				{tool.status === 'running' ? (
					<Loader2 className="size-[18px] animate-spin" />
				) : (
					<FileIcon
						mediaType={file?.media_type ?? ''}
						className="size-[18px]"
					/>
				)}
			</span>
			<span className="grid min-w-0 text-[13px] leading-[1.45]">
				<span className="truncate font-medium" title={name}>
					{name}
				</span>
				{detail ? (
					<span
						className={cn(
							'figures text-[12.5px] break-words text-muted-foreground',
							tool.status === 'failed' && 'text-signal-danger',
						)}
					>
						{detail}
					</span>
				) : null}
			</span>
		</>
	)
	return (
		<li>
			{file && isPdf(file.media_type) ? (
				<button
					type="button"
					aria-expanded={preview.openId === file.id}
					onClick={() => preview.open(file)}
					className={cn(
						DOCUMENT_CARD,
						'cursor-pointer hover:bg-secondary focus-visible:outline-2 focus-visible:outline-ring aria-expanded:bg-secondary',
					)}
				>
					{content}
				</button>
			) : (
				<div className={DOCUMENT_CARD}>{content}</div>
			)}
		</li>
	)
}

function ToolRow({ tool }: { tool: ToolView }) {
	return (
		<li>
			<details className="group">
				<summary
					className={cn(
						'flex cursor-pointer list-none items-center gap-1.5 rounded-sm py-0.5 text-[13px] text-muted-foreground hover:text-foreground focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring [&::-webkit-details-marker]:hidden',
						tool.status === 'failed' && 'text-signal-danger',
					)}
				>
					{tool.status === 'running' ? (
						<Loader2 aria-hidden="true" className="size-3.5 animate-spin" />
					) : (
						<ChevronRight
							aria-hidden="true"
							className="size-3.5 transition-transform duration-150 group-open:rotate-90"
						/>
					)}
					{toolHeadline(tool)}
				</summary>
				<dl className="mt-1 mb-1.5 ml-5 grid grid-cols-[auto_minmax(0,1fr)] gap-x-3 gap-y-0.5 text-xs">
					<dt className="text-muted-foreground">Outil</dt>
					<dd className="font-mono">{tool.name}</dd>
					{tool.arguments ? (
						<>
							<dt className="text-muted-foreground">Arguments</dt>
							<dd className="font-mono break-all">{tool.arguments}</dd>
						</>
					) : null}
					{tool.summary ? (
						<>
							<dt className="text-muted-foreground">Résultat</dt>
							<dd>{tool.summary}</dd>
						</>
					) : null}
					{tool.latencyMs !== undefined ? (
						<>
							<dt className="text-muted-foreground">Durée</dt>
							<dd className="figures font-mono">
								{formatCount(tool.latencyMs)} ms
							</dd>
						</>
					) : null}
				</dl>
			</details>
		</li>
	)
}

export function ToolCalls({ tools, preview }: Props) {
	if (tools.length === 0) return null
	return (
		<ul aria-label="Appels d’outils" className="flex flex-col gap-1.5">
			{tools.map((tool) =>
				tool.name === READ_DOCUMENT ? (
					<DocumentRow key={tool.id} tool={tool} preview={preview} />
				) : (
					<ToolRow key={tool.id} tool={tool} />
				),
			)}
		</ul>
	)
}
