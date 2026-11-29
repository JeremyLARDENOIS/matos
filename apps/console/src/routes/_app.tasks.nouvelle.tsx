import { createFileRoute } from '@tanstack/react-router'
import { NewTaskPage } from '#/domain/tasks/feature/new-task-page'

export const Route = createFileRoute('/_app/tasks/nouvelle')({
	validateSearch: (search: Record<string, unknown>): { agent?: string } =>
		typeof search.agent === 'string' && search.agent
			? { agent: search.agent }
			: {},
	component: NewTaskRoute,
})

function NewTaskRoute() {
	return <NewTaskPage agentId={Route.useSearch().agent} />
}
