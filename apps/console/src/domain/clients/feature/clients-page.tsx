import { Building2, Plus } from 'lucide-react'
import { useEffect, useState } from 'react'
import type { Schemas } from '#/api/api.client'
import { EmptyState } from '#/components/layout/empty-state'
import { InlineAlert } from '#/components/layout/inline-alert'
import { Page } from '#/components/layout/page'
import { PageHeader } from '#/components/layout/page-header'
import { Button } from '#/components/ui/button'
import { Skeleton } from '#/components/ui/skeleton'
import { clientErrorMessage } from '#/domain/clients/errors'
import {
	useClients,
	useCreateClient,
	useUpdateClient,
} from '#/domain/clients/hooks/use-clients'
import {
	type ClientDraft,
	createBody,
	draftOf,
	updateBody,
} from '#/domain/clients/model'
import { ClientCard } from '#/domain/clients/ui/client-card'
import { ClientDialog } from '#/domain/clients/ui/client-dialog'

const SEARCH_DELAY_MS = 250

type Editing =
	{ mode: 'create' } | { mode: 'edit'; client: Schemas.ClientResponse }

function useDebounced(value: string): string {
	const [debounced, setDebounced] = useState(value)
	useEffect(() => {
		const timer = setTimeout(() => setDebounced(value), SEARCH_DELAY_MS)
		return () => clearTimeout(timer)
	}, [value])
	return debounced
}

export function ClientsPage() {
	const [showArchived, setShowArchived] = useState(false)
	const [search, setSearch] = useState('')
	const [editing, setEditing] = useState<Editing | null>(null)
	const q = useDebounced(search.trim())
	const clients = useClients({ q, archived: showArchived })
	const create = useCreateClient()
	const update = useUpdateClient()
	const items = clients.data?.items ?? []
	const mutation = editing?.mode === 'edit' ? update : create

	const close = () => {
		setEditing(null)
		create.reset()
		update.reset()
	}

	const submit = (draft: ClientDraft) => {
		if (!editing) return
		if (editing.mode === 'create') {
			create.mutate({ body: createBody(draft) }, { onSuccess: close })
			return
		}
		update.mutate(
			{
				path: { client_id: editing.client.id },
				body: updateBody(editing.client, draft),
			},
			{ onSuccess: close },
		)
	}

	const toggleArchive = (client: Schemas.ClientResponse) =>
		update.mutate({
			path: { client_id: client.id },
			body: { archived: !client.archived },
		})

	return (
		<Page className="leading-[1.4]">
			<PageHeader
				title="Clients"
				description={
					clients.data
						? `${items.length} ${showArchived ? (items.length > 1 ? 'clients archivés' : 'client archivé') : items.length > 1 ? 'clients actifs' : 'client actif'}`
						: undefined
				}
				actions={
					<>
						<Button
							variant="outline"
							aria-pressed={showArchived}
							onClick={() => setShowArchived((value) => !value)}
						>
							{showArchived ? 'Voir les actifs' : 'Voir les archivés'}
						</Button>
						<Button onClick={() => setEditing({ mode: 'create' })}>
							<Plus aria-hidden="true" />
							Nouveau client
						</Button>
					</>
				}
			/>
			<input
				type="search"
				aria-label="Rechercher un client"
				placeholder="Rechercher un client"
				value={search}
				onChange={(event) => setSearch(event.target.value)}
				className="mb-4 w-full max-w-sm rounded-sm border bg-background px-[9px] py-1.5 text-[13px] text-foreground outline-none focus-visible:border-primary"
			/>
			{update.isError && editing === null ? (
				<InlineAlert tone="danger" className="mb-2.5">
					{clientErrorMessage(update.error)}
				</InlineAlert>
			) : null}
			{clients.isError ? (
				<InlineAlert tone="danger">
					Impossible de charger les clients.
				</InlineAlert>
			) : clients.isPending ? (
				<output className="grid grid-cols-[repeat(auto-fill,minmax(250px,1fr))] gap-2.5">
					<span className="sr-only">Chargement…</span>
					{['a', 'b', 'c'].map((key) => (
						<Skeleton key={key} className="h-28 rounded-lg" />
					))}
				</output>
			) : items.length === 0 ? (
				<EmptyState
					icon={Building2}
					title={showArchived ? 'Aucun client archivé' : 'Aucun client'}
					description={
						showArchived
							? 'Les clients archivés apparaissent ici.'
							: 'Crée un client pour y rattacher des projets.'
					}
				/>
			) : (
				<div className="grid grid-cols-[repeat(auto-fill,minmax(250px,1fr))] gap-2.5">
					{items.map((item) => (
						<ClientCard
							key={item.client.id}
							item={item}
							busy={update.isPending}
							onEdit={() => setEditing({ mode: 'edit', client: item.client })}
							onToggleArchive={() => toggleArchive(item.client)}
						/>
					))}
				</div>
			)}
			<ClientDialog
				open={editing !== null}
				mode={editing?.mode ?? 'create'}
				initial={editing?.mode === 'edit' ? draftOf(editing.client) : null}
				pending={mutation.isPending}
				error={mutation.isError ? clientErrorMessage(mutation.error) : null}
				onSubmit={submit}
				onClose={close}
			/>
		</Page>
	)
}
