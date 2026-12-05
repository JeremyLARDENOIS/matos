import { createFileRoute } from '@tanstack/react-router'
import { RunnersPage } from '#/domain/runners/feature/runners-page'

export const Route = createFileRoute('/_app/runners')({
	component: RunnersPage,
})
