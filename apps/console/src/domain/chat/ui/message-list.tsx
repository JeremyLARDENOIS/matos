import type { ReactNode } from 'react'
import { Markdown } from '#/components/markdown'
import { Badge } from '#/components/ui/badge'
import type { MessageView } from '#/domain/chat/chat-state'
import type { SentMessage } from '#/domain/chat/stream-turn'
import { type DocumentPreview, ToolCalls } from '#/domain/chat/ui/tool-calls'
import { MessageAttachments } from '#/domain/tasks/ui/attachment-chips'
import { cn } from '#/lib/utils'

interface Props {
	messages: ReadonlyArray<MessageView>
	renderCard: (proposal: MessageView['cards'][number]) => ReactNode
	preview: DocumentPreview
	pending?: SentMessage
	live?: ReactNode
}

function UserMessage({
	text,
	files,
	preview,
}: SentMessage & { preview: DocumentPreview }) {
	return (
		<div className="flex max-w-[85%] flex-col items-end gap-1">
			<MessageAttachments attachments={files} end pdf={preview} />
			<div className="max-w-full rounded-lg bg-muted px-3 py-2">
				<p className="text-sm leading-relaxed break-words whitespace-pre-wrap">
					{text}
				</p>
			</div>
		</div>
	)
}

export function AssistantMessage({
	message,
	renderCard,
	preview,
}: {
	message: MessageView
	renderCard: Props['renderCard']
	preview: DocumentPreview
}) {
	return (
		<div className="flex flex-col gap-3">
			<ToolCalls tools={message.tools} preview={preview} />
			{message.text ? (
				<Markdown
					source={message.text}
					className="text-sm leading-relaxed break-words"
				/>
			) : null}
			{message.cards.length > 0 ? (
				<ul aria-label="Cartes proposées" className="flex flex-col gap-2">
					{message.cards.map((proposal) => (
						<li key={proposal.cardId}>{renderCard(proposal)}</li>
					))}
				</ul>
			) : null}
			{message.status === 'interrupted' ? (
				<Badge variant="neutral">Réponse interrompue</Badge>
			) : null}
			{message.status === 'failed' ? (
				<Badge variant="danger">Le Capitaine n’a pas pu répondre</Badge>
			) : null}
		</div>
	)
}

export function MessageList({
	messages,
	renderCard,
	preview,
	pending,
	live,
}: Props) {
	return (
		<ol
			aria-label="Messages"
			aria-live="polite"
			className="flex flex-col gap-5"
		>
			{messages.map((message) => (
				<li
					key={message.id}
					data-role={message.role}
					className={cn(message.role === 'user' && 'flex justify-end')}
				>
					{message.role === 'user' ? (
						<UserMessage
							text={message.text}
							files={message.files}
							preview={preview}
						/>
					) : (
						<AssistantMessage
							message={message}
							renderCard={renderCard}
							preview={preview}
						/>
					)}
				</li>
			))}
			{pending ? (
				<li data-role="user" className="flex justify-end">
					<UserMessage
						text={pending.text}
						files={pending.files}
						preview={preview}
					/>
				</li>
			) : null}
			{live ? (
				<li data-role="assistant" aria-busy="true">
					{live}
				</li>
			) : null}
		</ol>
	)
}
