import { useState } from 'react'
import type { Schemas } from '#/api/api.client'
import { InlineAlert } from '#/components/layout/inline-alert'
import { SectionTitle } from '#/components/layout/section-title'
import { Button } from '#/components/ui/button'
import { Skeleton } from '#/components/ui/skeleton'
import { kindName } from '#/domain/providers/model'
import { type PriceDraft, priceDraftOf } from '#/domain/providers/prices'
import { CTL } from '#/domain/sources/ui/kit'
import { formatUsd, type Money } from '#/lib/format'

interface Props {
	models: ReadonlyArray<Schemas.ModelResponse>
	money: Money
	canManage: boolean
	loading: boolean
	error: boolean
	saving: boolean
	saveError: string | null
	onSave: (
		model: Schemas.ModelResponse,
		draft: PriceDraft,
		done: () => void,
	) => string | null
	onRetry: () => void
}

const perMillion = (micros: number | null | undefined, money: Money): string =>
	micros === null || micros === undefined
		? '—'
		: `${formatUsd(micros / 1_000_000, money)} / M`

interface ItemProps {
	model: Schemas.ModelResponse
	money: Money
	canManage: boolean
	saving: boolean
	editing: boolean
	onEdit: () => void
	onCancel: () => void
	onSave: Props['onSave']
}

function PriceItem({
	model,
	money,
	canManage,
	saving,
	editing,
	onEdit,
	onCancel,
	onSave,
}: ItemProps) {
	const [draft, setDraft] = useState<PriceDraft>(() =>
		priceDraftOf(model, money),
	)
	const [invalid, setInvalid] = useState<string | null>(null)
	return (
		<li className="flex flex-wrap items-center gap-x-4 gap-y-2 border-b py-3">
			<span className="min-w-0 flex-[1_1_220px]">
				<span className="block truncate font-mono text-[13px] font-semibold">
					{model.id}
				</span>
				<span className="mt-0.5 block text-[13px] text-muted-foreground">
					{kindName(model.provider)}
				</span>
			</span>
			{editing ? (
				<form
					aria-label={`Modifier le prix : ${model.id}`}
					className="flex flex-wrap items-center gap-2"
					onSubmit={(event) => {
						event.preventDefault()
						setInvalid(onSave(model, draft, onCancel))
					}}
				>
					<label className="flex items-center gap-1.5 text-xs text-muted-foreground">
						Entrée ({money.currency} / M)
						<input
							inputMode="decimal"
							aria-label={`Prix d'entrée par million de jetons : ${model.id}`}
							value={draft.input}
							onChange={(e) => setDraft({ ...draft, input: e.target.value })}
							className={`${CTL} w-24`}
						/>
					</label>
					<label className="flex items-center gap-1.5 text-xs text-muted-foreground">
						Sortie ({money.currency} / M)
						<input
							inputMode="decimal"
							aria-label={`Prix de sortie par million de jetons : ${model.id}`}
							value={draft.output}
							onChange={(e) => setDraft({ ...draft, output: e.target.value })}
							className={`${CTL} w-24`}
						/>
					</label>
					<Button type="submit" size="sm" disabled={saving}>
						{saving ? 'Enregistrement…' : 'Enregistrer'}
					</Button>
					<Button type="button" size="sm" variant="ghost" onClick={onCancel}>
						Annuler
					</Button>
					{invalid ? (
						<InlineAlert tone="danger" className="w-full">
							{invalid}
						</InlineAlert>
					) : null}
				</form>
			) : (
				<>
					<span className="figures w-[150px] font-mono text-[13px]">
						<span className="sr-only">Entrée : </span>
						{perMillion(model.price?.input_per_mtok_micros, money)}
					</span>
					<span className="figures w-[150px] font-mono text-[13px]">
						<span className="sr-only">Sortie : </span>
						{perMillion(model.price?.output_per_mtok_micros, money)}
					</span>
					<span className="w-24">
						{model.price?.custom ? (
							<span className="rounded-sm bg-tile px-2 py-0.5 text-[11.5px] font-semibold text-foreground/80">
								Personnalisé
							</span>
						) : null}
					</span>
					{canManage ? (
						<Button
							size="sm"
							variant="outline"
							aria-label={`Modifier le prix : ${model.id}`}
							onClick={() => {
								setDraft(priceDraftOf(model, money))
								setInvalid(null)
								onEdit()
							}}
						>
							Modifier
						</Button>
					) : null}
				</>
			)}
		</li>
	)
}

export function ModelPrices({
	models,
	money,
	canManage,
	loading,
	error,
	saving,
	saveError,
	onSave,
	onRetry,
}: Props) {
	const [editing, setEditing] = useState<string | null>(null)
	const keyOf = (model: Schemas.ModelResponse) =>
		`${model.provider}:${model.id}`
	return (
		<section aria-labelledby="prices-title" className="mt-6">
			<SectionTitle
				id="prices-title"
				title="Prix des modèles"
				description="Ce que coûte un million de jetons : les budgets estiment chaque appel avec ces prix."
			/>
			{error ? (
				<div role="alert">
					<p className="m-0 mb-3 text-[13px] text-muted-foreground">
						Impossible de charger les prix des modèles.
					</p>
					<Button variant="outline" onClick={onRetry}>
						Réessayer
					</Button>
				</div>
			) : loading ? (
				<output className="grid gap-2">
					<span className="sr-only">Chargement des prix…</span>
					{['a', 'b', 'c'].map((key) => (
						<Skeleton key={key} className="h-12" />
					))}
				</output>
			) : models.length === 0 ? (
				<p className="m-0 text-[13px] text-muted-foreground">
					Aucun modèle : ajoute une clé pour voir les modèles de son
					fournisseur.
				</p>
			) : (
				<ul className="m-0 list-none border-t p-0">
					{models.map((model) => (
						<PriceItem
							key={keyOf(model)}
							model={model}
							money={money}
							canManage={canManage}
							saving={saving}
							editing={editing === keyOf(model)}
							onEdit={() => setEditing(keyOf(model))}
							onCancel={() => setEditing(null)}
							onSave={onSave}
						/>
					))}
				</ul>
			)}
			{saveError ? (
				<InlineAlert tone="danger" className="mt-3">
					{saveError}
				</InlineAlert>
			) : null}
		</section>
	)
}
