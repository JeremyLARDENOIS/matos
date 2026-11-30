import { createFileRoute } from '@tanstack/react-router'
import { OrganizationPage } from '#/domain/organization/feature/organization-page'

export const Route = createFileRoute('/_app/settings/organization')({
	component: OrganizationPage,
})
