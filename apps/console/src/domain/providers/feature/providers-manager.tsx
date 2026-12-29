import { useState } from 'react'
import { useNotice } from '#/components/layout/notice'
import {
	AlertDialog,
	AlertDialogAction,
	AlertDialogCancel,
	AlertDialogContent,
	AlertDialogDescription,
	AlertDialogFooter,
	AlertDialogHeader,
	AlertDialogTitle,
} from '#/components/ui/alert-dialog'
import type { ProviderKeysApi } from '#/domain/providers/hooks/use-providers'
import {
	buildAddBody,
	buildEditBody,
	describeDeleteError,
	describeSaveError,
	describeTestError,
	type Provider,
	type ProviderDraft,
	type ProviderScope,
	providersOf,
	providerType,
} from '#/domain/providers/model'
import {
	ProviderDialog,
	type ProviderDialogTarget,
} from '#/domain/providers/ui/provider-dialog'
import { ProviderRouting } from '#/domain/providers/ui/provider-routing'
import type { TestState } from '#/domain/providers/ui/provider-row'
import { ProvidersSection } from '#/domain/providers/ui/providers-section'

export interface ProviderSource {
	scope: ProviderScope
	api: ProviderKeysApi
	canManage: boolean
}

interface Props {
	sources: ReadonlyArray<ProviderSource>
}

export function ProvidersManager({ sources }: Props) {
	const [notice, setNotice] = useNotice()
	const [dialog, setDialog] = useState<ProviderDialogTarget | null>(null)
	const [deleting, setDeleting] = useState<Provider | null>(null)
	const [saveError, setSaveError] = useState<string | null>(null)
	const [tests, setTests] = useState<Record<string, TestState>>({})

	const providers = sources.flatMap(({ api, scope }) =>
		providersOf(api.groups, scope),
	)
	const managed = sources.filter((source) => source.canManage)
	const routed = managed.flatMap(({ api, scope }) =>
		api.groups
			.filter((group) => group.keys.length > 1)
			.map((group) => ({ scope, group })),
	)
	const pending = sources.some(({ api }) => api.pending)
	const apiOf = (scope: ProviderScope) =>
		sources.find((source) => source.scope === scope)?.api

	const open = (target: ProviderDialogTarget | null) => {
		setSaveError(null)
		setDialog(target)
	}
	const failure = (error: unknown) => setNotice(describeSaveError(error))

	const submit = async (target: ProviderDialogTarget, draft: ProviderDraft) => {
		setSaveError(null)
		const api = apiOf(draft.scope)
		try {
			if (target.mode === 'edit') {
				await api?.updateKey(target.provider.id, buildEditBody(draft))
			} else {
				await api?.addKey(providerType(draft.type).kind, buildAddBody(draft))
			}
			setNotice(
				target.mode === 'edit' ? 'Fournisseur modifié' : 'Fournisseur ajouté',
			)
			open(null)
		} catch (error) {
			setSaveError(describeSaveError(error))
		}
	}

	const toggle = (provider: Provider, enabled: boolean) =>
		apiOf(provider.scope)
			?.updateKey(provider.id, { enabled })
			.then(
				() =>
					setNotice(enabled ? 'Fournisseur activé' : 'Fournisseur désactivé'),
				failure,
			)

	const runTest = (provider: Provider) => {
		const report = (state: TestState) =>
			setTests((prev) => ({ ...prev, [provider.id]: state }))
		return apiOf(provider.scope)
			?.testKey(provider.id)
			.then(
				(result) =>
					report(
						result.ok
							? { ok: true }
							: {
									ok: false,
									message:
										result.error ?? 'Le fournisseur a refusé la connexion.',
								},
					),
				(error) => report({ ok: false, message: describeTestError(error) }),
			)
	}

	const confirmDelete = () => {
		if (!deleting) return
		setDeleting(null)
		void apiOf(deleting.scope)
			?.removeKey(deleting.id)
			.then(
				() => setNotice('Fournisseur supprimé'),
				(error) => setNotice(describeDeleteError(error)),
			)
	}

	return (
		<>
			<ProvidersSection
				providers={providers}
				manages={(scope) => managed.some((source) => source.scope === scope)}
				now={Date.now()}
				loading={sources.some(({ api }) => api.loading)}
				error={sources.some(({ api }) => api.error)}
				notice={notice}
				busy={pending}
				tests={tests}
				advanced={
					<ProviderRouting
						groups={routed}
						busy={pending}
						onStrategy={({ scope, group }, strategy) =>
							void apiOf(scope)
								?.setRouting(group.kind, strategy)
								.then(() => setNotice('Ordre enregistré'), failure)
						}
					/>
				}
				onRetry={() => {
					for (const { api } of sources) if (api.error) api.refetch()
				}}
				onAdd={() =>
					open({ mode: 'add', scopes: managed.map(({ scope }) => scope) })
				}
				onToggle={(provider, enabled) => void toggle(provider, enabled)}
				onTest={(provider) => void runTest(provider)}
				onEdit={(provider) =>
					open({
						mode: 'edit',
						provider,
						askPriority: routed.some(
							({ scope, group }) =>
								scope === provider.scope && group.kind === provider.kind,
						),
					})
				}
				onDelete={setDeleting}
			/>
			<ProviderDialog
				target={dialog}
				pending={pending}
				error={saveError}
				onSubmit={(target, draft) => void submit(target, draft)}
				onClose={() => open(null)}
			/>
			<AlertDialog
				open={deleting !== null}
				onOpenChange={(next) => (next ? null : setDeleting(null))}
			>
				<AlertDialogContent>
					<AlertDialogHeader>
						<AlertDialogTitle>Supprimer {deleting?.name} ?</AlertDialogTitle>
						<AlertDialogDescription>
							Les agents qui l'utilisent passeront sur leur modèle de repli.
							Sans repli, leurs tâches seront refusées.
						</AlertDialogDescription>
					</AlertDialogHeader>
					<AlertDialogFooter>
						<AlertDialogCancel>Annuler</AlertDialogCancel>
						<AlertDialogAction onClick={confirmDelete}>
							Supprimer
						</AlertDialogAction>
					</AlertDialogFooter>
				</AlertDialogContent>
			</AlertDialog>
		</>
	)
}
