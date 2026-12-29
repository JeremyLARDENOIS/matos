import { createFileRoute } from '@tanstack/react-router'
import { OrganizationProvidersPage } from '#/domain/providers/feature/organization-providers-page'

export const Route = createFileRoute('/_app/settings/providers')({
	component: OrganizationProvidersPage,
})
