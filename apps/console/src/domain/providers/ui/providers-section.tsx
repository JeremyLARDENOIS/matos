import { KeyRound, Plus } from 'lucide-react'
import type { ReactNode } from 'react'
import { EmptyState } from '#/components/layout/empty-state'
import { InlineAlert } from '#/components/layout/inline-alert'
import { Notice } from '#/components/layout/notice'
import { SectionTitle } from '#/components/layout/section-title'
import { Button } from '#/components/ui/button'
import { Skeleton } from '#/components/ui/skeleton'
import type { Provider, ProviderScope } from '#/domain/providers/model'
import {
	type ProviderActions,
	ProviderRow,
	type TestState,
} from '#/domain/providers/ui/provider-row'

interface Props extends ProviderActions {
	providers: ReadonlyArray<Provider>
	manages: (scope: ProviderScope) => boolean
	now: number
	loading: boolean
	error: boolean
	notice: string | null
	busy: boolean
	tests: Readonly<Record<string, TestState>>
	advanced: ReactNode
	onRetry: () => void
	onAdd: () => void
}

export function ProvidersSection({
	providers,
	manages,
	now,
	loading,
	error,
	notice,
	busy,
	tests,
	advanced,
	onRetry,
	onAdd,
	...actions
}: Props) {
	const add = (
		<Button
			variant="secondary"
			disabled={busy}
			onClick={onAdd}
			className="h-[34px] rounded-md px-3.5 squircle"
		>
			<Plus aria-hidden="true" />
			Ajouter un fournisseur
		</Button>
	)
	const listed = !loading && providers.length > 0
	return (
		<section aria-labelledby="providers-title">
			<SectionTitle
				id="providers-title"
				title="Fournisseurs"
				description="Chacun donne accès à ses modèles."
				actions={listed ? add : null}
			/>
			<Notice message={notice} />
			{listed ? (
				<>
					{error ? (
						<InlineAlert tone="danger" className="mb-3">
							Une partie des fournisseurs n'a pas pu être chargée.
						</InlineAlert>
					) : null}
					<ul className="squircle m-0 list-none divide-y divide-hairline overflow-hidden rounded-xl border bg-card p-0">
						{providers.map((provider) => (
							<ProviderRow
								key={provider.id}
								provider={provider}
								now={now}
								manageable={manages(provider.scope)}
								busy={busy}
								test={tests[provider.id]}
								{...actions}
							/>
						))}
					</ul>
					{advanced}
				</>
			) : loading ? (
				<output className="grid gap-2">
					<span className="sr-only">Chargement des fournisseurs…</span>
					<Skeleton className="h-32 rounded-xl squircle" />
				</output>
			) : error ? (
				<div role="alert">
					<p className="m-0 mb-3 text-[13px] text-muted-foreground">
						Impossible de charger les fournisseurs.
					</p>
					<Button variant="outline" onClick={onRetry}>
						Réessayer
					</Button>
				</div>
			) : (
				<EmptyState
					icon={KeyRound}
					title="Aucun fournisseur"
					description="Un agent a besoin d'un fournisseur pour travailler : Claude Code, Anthropic, OpenAI…"
					action={add}
				/>
			)}
		</section>
	)
}
