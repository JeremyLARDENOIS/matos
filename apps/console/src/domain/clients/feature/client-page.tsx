import { Link } from '@tanstack/react-router'
import { useState } from 'react'
import { InlineAlert } from '#/components/layout/inline-alert'
import { Page } from '#/components/layout/page'
import { PageHeader } from '#/components/layout/page-header'
import { Badge } from '#/components/ui/badge'
import { Button } from '#/components/ui/button'
import { Skeleton } from '#/components/ui/skeleton'
import { clientErrorMessage } from '#/domain/clients/errors'
import { useClient, useUpdateClient } from '#/domain/clients/hooks/use-clients'
import type { ClientDraft } from '#/domain/clients/model'
import { COLUMN_LABELS, draftOf, updateBody } from '#/domain/clients/model'
import { ClientDialog } from '#/domain/clients/ui/client-dialog'
import { IntegrationInstancesSection } from '#/domain/clients/ui/integration-instances-section'
import { formatCount } from '#/lib/format'

interface Props {
	clientId: string
}

export function ClientPage({ clientId }: Props) {
	const detail = useClient(clientId)
	const update = useUpdateClient()
	const [editing, setEditing] = useState(false)

	if (detail.isError) {
		return (
			<Page>
				<InlineAlert tone="danger">
					Impossible de charger le client.
				</InlineAlert>
			</Page>
		)
	}
	if (detail.isPending) {
		return (
			<Page>
				<output className="grid gap-2.5">
					<span className="sr-only">Chargement…</span>
					<Skeleton className="h-10 w-64" />
					<Skeleton className="h-28 rounded-lg" />
				</output>
			</Page>
		)
	}

	const { client, projects, cards } = detail.data

	const close = () => {
		setEditing(false)
		update.reset()
	}

	const submit = (draft: ClientDraft) =>
		update.mutate(
			{ path: { client_id: client.id }, body: updateBody(client, draft) },
			{ onSuccess: close },
		)

	const toggleArchive = () =>
		update.mutate({
			path: { client_id: client.id },
			body: { archived: !client.archived },
		})

	return (
		<Page className="leading-[1.4]">
			<PageHeader
				title={client.name}
				meta={client.archived ? <Badge variant="muted">Archivé</Badge> : null}
				description={
					client.aliases.length > 0 ? client.aliases.join(' · ') : undefined
				}
				actions={
					<>
						<Button variant="outline" onClick={() => setEditing(true)}>
							Modifier
						</Button>
						<Button
							variant="outline"
							onClick={toggleArchive}
							disabled={update.isPending}
						>
							{client.archived ? 'Restaurer' : 'Archiver'}
						</Button>
					</>
				}
			/>
			{update.isError && !editing ? (
				<InlineAlert tone="danger" className="mb-2.5">
					{clientErrorMessage(update.error)}
				</InlineAlert>
			) : null}
			<p className="m-0 mb-5 text-[13px]">
				<Link to="/clients" className="text-primary-ink">
					Tous les clients
				</Link>
			</p>
			<section aria-labelledby="client-notes-title" className="mb-6">
				<h2
					id="client-notes-title"
					className="m-0 mb-2 text-[13px] font-semibold"
				>
					Notes
				</h2>
				<p className="m-0 whitespace-pre-wrap text-muted-foreground">
					{client.notes || 'Aucune note.'}
				</p>
			</section>
			<section aria-labelledby="client-projects-title" className="mb-6">
				<h2
					id="client-projects-title"
					className="m-0 mb-2 text-[13px] font-semibold"
				>
					Projets
				</h2>
				{projects.length === 0 ? (
					<p className="m-0 text-muted-foreground">Aucun projet.</p>
				) : (
					<ul className="m-0 grid list-none gap-1.5 p-0">
						{projects.map((project) => (
							<li key={project.id}>
								<Link to="/projects" className="text-primary-ink">
									{project.name}
								</Link>
								{project.repository ? (
									<span className="ml-2 font-mono text-[11.5px] text-faint">
										{project.repository}
									</span>
								) : null}
							</li>
						))}
					</ul>
				)}
			</section>
			<section aria-labelledby="client-cards-title">
				<h2
					id="client-cards-title"
					className="m-0 mb-2 text-[13px] font-semibold"
				>
					Cartes par colonne
				</h2>
				<dl className="m-0 grid grid-cols-[repeat(auto-fill,minmax(130px,1fr))] gap-2.5">
					{cards.map((entry) => (
						<div
							key={entry.column}
							className="rounded-lg border bg-card px-3 py-2"
						>
							<dt className="text-xs text-muted-foreground">
								{COLUMN_LABELS[entry.column]}
							</dt>
							<dd className="m-0 text-lg tabular-nums">
								{formatCount(entry.cards)}
							</dd>
						</div>
					))}
				</dl>
			</section>
			<div className="mt-6">
				<IntegrationInstancesSection
					clientId={client.id}
					archived={client.archived}
				/>
			</div>
			<ClientDialog
				open={editing}
				mode="edit"
				initial={draftOf(client)}
				pending={update.isPending}
				error={update.isError ? clientErrorMessage(update.error) : null}
				onSubmit={submit}
				onClose={close}
			/>
		</Page>
	)
}
