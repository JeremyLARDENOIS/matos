import { createFileRoute } from '@tanstack/react-router'
import { ClientPage } from '#/domain/clients/feature/client-page'

export const Route = createFileRoute('/_app/clients/$clientId')({
	component: ClientRoute,
})

function ClientRoute() {
	const { clientId } = Route.useParams()
	return <ClientPage clientId={clientId} />
}
