import { createFileRoute } from '@tanstack/react-router'
import { ChatPage } from '#/domain/chat/feature/chat-page'

export const Route = createFileRoute('/_app/chat/$conversationId')({
	component: ChatRoute,
})

function ChatRoute() {
	const { conversationId } = Route.useParams()
	return <ChatPage key={conversationId} conversationId={conversationId} />
}
