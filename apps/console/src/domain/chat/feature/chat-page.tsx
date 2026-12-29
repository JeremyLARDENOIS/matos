import { Link } from '@tanstack/react-router'
import { ArrowLeft, Square } from 'lucide-react'
import { useEffect, useRef, useState } from 'react'
import { InlineAlert } from '#/components/layout/inline-alert'
import { Page } from '#/components/layout/page'
import { PageHeader } from '#/components/layout/page-header'
import { Button } from '#/components/ui/button'
import { Skeleton } from '#/components/ui/skeleton'
import {
	CONVERSATION_FULL_MESSAGE,
	chatErrorMessage,
} from '#/domain/chat/chat-errors'
import {
	type MessageView,
	messageViews,
	needsAnswer,
} from '#/domain/chat/chat-state'
import { useChatTurn } from '#/domain/chat/hooks/use-chat-turn'
import {
	useConversation,
	useUpdateConversation,
} from '#/domain/chat/hooks/use-conversations'
import { AssistantMessage, MessageList } from '#/domain/chat/ui/message-list'
import { ProposalCard } from '#/domain/chat/ui/proposal-card'
import type { DocumentPreview } from '#/domain/chat/ui/tool-calls'
import { useGithubRepositoryChoices } from '#/domain/integrations/hooks/use-github'
import {
	type MessageFile,
	useAttachmentDrafts,
} from '#/domain/tasks/hooks/use-attachment-drafts'
import { conversationOffer } from '#/domain/tasks/repository-offer'
import { AttachMenu } from '#/domain/tasks/ui/attach-menu'
import { DraftChips } from '#/domain/tasks/ui/attachment-chips'
import { Composer, ComposerChips } from '#/domain/tasks/ui/composer'
import { fileGestures } from '#/domain/tasks/ui/composer-files'
import { PdfPanel, PdfSheet } from '#/domain/tasks/ui/pdf-preview'
import { RepositoryChips } from '#/domain/tasks/ui/repository-chips'
import { useMediaQuery } from '#/hooks/use-media-query'
import { formatTokens } from '#/lib/format'

interface Props {
	conversationId: string
}

function renderCard(proposal: MessageView['cards'][number]) {
	return <ProposalCard proposal={proposal} />
}

export function ChatPage({ conversationId }: Props) {
	const conversation = useConversation(conversationId)
	const turn = useChatTurn(conversationId)
	const installation = useGithubRepositoryChoices()
	const update = useUpdateConversation()
	const files = useAttachmentDrafts('readable')
	const [value, setValue] = useState('')
	const [opened, setOpened] = useState<MessageFile | null>(null)
	const beside = useMediaQuery('(min-width: 1024px)')
	const started = useRef<string | undefined>(undefined)
	const { send, abort } = turn
	const streaming = turn.state.status === 'streaming'
	const data = conversation.data
	const lastId = data?.messages.at(-1)?.id

	useEffect(
		() => () => {
			started.current = undefined
		},
		[],
	)

	useEffect(() => {
		if (!data || streaming || lastId === undefined) return
		if (!needsAnswer(data.messages) || started.current === lastId) return
		started.current = lastId
		void send()
	}, [data, streaming, lastId, send])

	function submit() {
		const message = value.trim()
		if (message === '' || streaming || update.isPending || files.pending) return
		setValue('')
		files.reset()
		void send({ text: message, files: files.ready })
	}

	if (conversation.isError) {
		return (
			<Page>
				<InlineAlert tone="danger">
					{chatErrorMessage(conversation.error)}
				</InlineAlert>
			</Page>
		)
	}

	if (!data) {
		return (
			<Page>
				<Skeleton className="h-8 w-64" />
				<Skeleton className="h-24 w-full" />
				<span className="sr-only">Chargement…</span>
			</Page>
		)
	}

	const repositories =
		(update.isPending ? update.variables.body.repositories : null) ??
		data.conversation.repositories
	const changeRepositories = (next: string[]) =>
		update.mutate({
			path: { id: conversationId },
			body: { repositories: next },
		})

	const messages = messageViews(data.messages)
	const { full, model, input_tokens, output_tokens } = data.conversation
	const draft = turn.state.draft
	const pending = streaming ? turn.state.pendingMessage : undefined
	const preview: DocumentPreview = {
		files: [
			...messages.flatMap((message) => message.files),
			...(pending?.files ?? []),
		],
		openId: opened?.id,
		open: setOpened,
	}
	const live: MessageView | undefined = streaming
		? {
				id: 'live',
				role: 'assistant',
				text: draft.text,
				status: 'complete',
				tools: draft.tools,
				cards: draft.cards,
				files: [],
			}
		: undefined
	const empty =
		live !== undefined &&
		live.text === '' &&
		live.tools.length === 0 &&
		live.cards.length === 0

	return (
		<div className="flex min-w-0 flex-1">
			<Page className="flex-1">
				<PageHeader
					leading={
						<Link
							to="/chat"
							className="inline-flex w-fit items-center gap-1.5 text-[13px] text-muted-foreground hover:text-foreground"
						>
							<ArrowLeft aria-hidden="true" className="size-3.5" />
							Conversations
						</Link>
					}
					title={data.conversation.title}
					description={
						<span className="figures">
							{model ? `${model} · ` : ''}
							{formatTokens(input_tokens + output_tokens)} tokens
						</span>
					}
				/>
				<MessageList
					messages={messages}
					renderCard={renderCard}
					preview={preview}
					pending={pending}
					live={
						live ? (
							empty ? (
								<output className="block text-sm text-muted-foreground">
									Le Capitaine réfléchit…
								</output>
							) : (
								<AssistantMessage
									message={live}
									renderCard={renderCard}
									preview={preview}
								/>
							)
						) : undefined
					}
				/>
				{turn.state.error ? (
					<InlineAlert tone="danger" className="mt-4">
						{turn.state.error}
					</InlineAlert>
				) : null}
				{update.isError ? (
					<InlineAlert tone="danger" className="mt-4">
						Le changement de dépôts a échoué. Réessaie.
					</InlineAlert>
				) : null}
				{full ? (
					<InlineAlert tone="info" className="mt-4">
						{CONVERSATION_FULL_MESSAGE}{' '}
						<Link to="/chat" className="underline underline-offset-4">
							Nouvelle conversation
						</Link>
					</InlineAlert>
				) : null}
				<Composer
					className="sticky bottom-0 mt-5"
					label="Message au Capitaine"
					placeholder="Répondre au Capitaine…"
					value={value}
					onValueChange={setValue}
					onSubmit={submit}
					submitLabel="Envoyer"
					submitDisabled={
						streaming ||
						full ||
						update.isPending ||
						files.pending ||
						value.trim() === ''
					}
					chips={
						<>
							<DraftChips
								drafts={files.drafts}
								notice={files.notice}
								onRemove={files.remove}
							/>
							{repositories.length > 0 ? (
								<ComposerChips>
									<RepositoryChips
										repositories={repositories}
										onChange={changeRepositories}
									/>
								</ComposerChips>
							) : null}
						</>
					}
					{...fileGestures(files.add)}
					attach={
						<AttachMenu
							repositories={conversationOffer(installation, repositories)}
							repos={repositories}
							onRepos={changeRepositories}
							onFiles={files.add}
							fileKind="readable"
						/>
					}
					actions={
						streaming ? (
							<Button variant="outline" size="sm" onClick={abort}>
								<Square aria-hidden="true" />
								Arrêter
							</Button>
						) : null
					}
				/>
			</Page>
			{beside ? (
				opened ? (
					<PdfPanel file={opened} onClose={() => setOpened(null)} />
				) : null
			) : (
				<PdfSheet file={opened} onClose={() => setOpened(null)} />
			)}
		</div>
	)
}
