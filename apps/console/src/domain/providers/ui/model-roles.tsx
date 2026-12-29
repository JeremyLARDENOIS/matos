import { InlineAlert } from '#/components/layout/inline-alert'
import { Notice } from '#/components/layout/notice'
import { SectionTitle } from '#/components/layout/section-title'
import { Button } from '#/components/ui/button'
import { Skeleton } from '#/components/ui/skeleton'
import {
	type ModelChoice,
	type ModelChoiceGroup,
	type ModelSource,
	NO_CHOICE,
} from '#/domain/agent-team/model-choice'
import { ModelPicker } from '#/domain/agent-team/ui/model-picker'
import { SettingsGroup } from '#/domain/organization/ui/settings-group'
import type { InputsOf } from '#/domain/providers/model-inputs'
import {
	type FallbackRole,
	ROLE_GROUPS,
	type RoleKey,
	type RoleSpec,
} from '#/domain/providers/roles'
import { InputTag } from '#/domain/providers/ui/input-tag'
import { cn } from '#/lib/utils'

export interface RoleRow {
	spec: RoleSpec
	choice: ModelChoice
	/** Modèle effectivement servi, ou `null` quand l'étape reste sur son repli. */
	model: string | null
	provider: string | null
	where: 'Local' | 'Cloud' | null
	/** Compte retenu, quand on le connaît. */
	account?: string
	/** D'où vient le modèle quand aucun compte n'est retenu parmi plusieurs. */
	source?: ModelSource
	groups: ReadonlyArray<ModelChoiceGroup>
	/** Le compte retenu n'est plus utilisable. */
	gone?: boolean
	/** Comptes entre lesquels Matos choisit, faute de compte retenu. */
	candidates?: number
	/** Prérempli d'après les prix du catalogue, pas encore enregistré. */
	suggested?: boolean
	unavailable?: boolean
	/** Seul un fournisseur personnel sert ce modèle. */
	personal?: boolean
	/** Seul un jeton Claude Code ouvre ce fournisseur : l'étape échouera. */
	tokenOnly?: boolean
	/** Premier modèle de repli de l'étape, absent pour une étape sans repli possible. */
	fallback?: {
		choice: ModelChoice
		source?: ModelSource
		groups: ReadonlyArray<ModelChoiceGroup>
		gone?: boolean
	}
}

interface Props {
	rows: ReadonlyArray<RoleRow>
	inputsOf: InputsOf
	canManage: boolean
	loading: boolean
	error: boolean
	dirty: boolean
	saving: boolean
	missing: ReadonlyArray<string>
	saveError: string | null
	notice: string | null
	onChange: (key: RoleKey, choice: ModelChoice) => void
	onFallback: (role: FallbackRole, choice: ModelChoice) => void
	onSave: () => void
	onReset: () => void
	onRetry: () => void
}

export function ModelRoles({
	rows,
	inputsOf,
	canManage,
	loading,
	error,
	dirty,
	saving,
	missing,
	saveError,
	notice,
	onChange,
	onFallback,
	onSave,
	onReset,
	onRetry,
}: Props) {
	const broken = rows.filter((row) => row.tokenOnly)
	return (
		<section aria-labelledby="steps-title" className="max-w-[760px]">
			<SectionTitle
				id="steps-title"
				title="Étapes"
				description="Quel modèle fait quoi."
			/>
			{error ? (
				<div role="alert">
					<p className="m-0 mb-3 text-[13px] text-muted-foreground">
						Impossible de charger les modèles des étapes.
					</p>
					<Button variant="outline" onClick={onRetry}>
						Réessayer
					</Button>
				</div>
			) : loading ? (
				<output className="grid gap-2">
					<span className="sr-only">Chargement des étapes…</span>
					{['a', 'b', 'c'].map((key) => (
						<Skeleton key={key} className="h-14" />
					))}
				</output>
			) : (
				<>
					{broken.length > 0 ? (
						<p className="m-0 mb-5 rounded-md bg-signal-attention-soft px-3.5 py-2.5 text-[13px] text-signal-attention-ink">
							<strong className="font-medium">
								{broken.length > 1
									? `${broken.length} étapes ne marcheront pas : `
									: '1 étape ne marchera pas : '}
								{broken.map((row) => row.spec.label).join(', ')}.
							</strong>{' '}
							Ton fournisseur Anthropic est un jeton Claude Code. Il sert
							seulement les agents qui travaillent sur un dépôt. Ajoute une clé
							API Anthropic, ou choisis le modèle d'un autre fournisseur.
						</p>
					) : null}
					<div className="flex flex-col gap-7">
						{ROLE_GROUPS.map((group) => (
							<SettingsGroup key={group.id} id={group.id} title={group.title}>
								<ul className="m-0 list-none divide-y divide-hairline p-0">
									{group.roles.flatMap((key) => {
										const row = rows.find((r) => r.spec.key === key)
										return row
											? [
													<StepRow
														key={key}
														row={row}
														inputsOf={inputsOf}
														canManage={canManage}
														saving={saving}
														onChange={onChange}
														onFallback={onFallback}
													/>,
												]
											: []
									})}
								</ul>
							</SettingsGroup>
						))}
					</div>
					{canManage && dirty ? (
						<div className="mt-4 flex flex-wrap items-center gap-2">
							<Button
								className="h-9 rounded-md px-3.5 text-sm squircle"
								disabled={saving || missing.length > 0}
								onClick={onSave}
							>
								{saving ? 'Enregistrement…' : 'Enregistrer'}
							</Button>
							<Button variant="ghost" disabled={saving} onClick={onReset}>
								Annuler
							</Button>
							{missing.length > 0 ? (
								<span className="text-[13px] text-muted-foreground">
									Choisis un modèle pour : {missing.join(', ')}.
								</span>
							) : null}
						</div>
					) : null}
					{saveError ? (
						<InlineAlert tone="danger" className="mt-3">
							{saveError}
						</InlineAlert>
					) : null}
					<Notice message={notice} />
					<p className="m-0 mt-3 ml-1 text-[12.5px] text-muted-foreground">
						Une étape utilise seulement le compte choisi. Le repli sert quand ce
						compte échoue. Un fournisseur personnel ne sert que les tâches
						lancées par la personne qui l'a ajouté. La Recherche demande un
						fournisseur de l'organisation. Seuls les admins (rôle FerrisKey{' '}
						<span className="font-mono text-xs">matos-admin</span>) changent ces
						choix. Les membres les voient en lecture.
					</p>
				</>
			)}
		</section>
	)
}

interface RowProps {
	row: RoleRow
	inputsOf: InputsOf
	canManage: boolean
	saving: boolean
	onChange: (key: RoleKey, choice: ModelChoice) => void
	onFallback: (role: FallbackRole, choice: ModelChoice) => void
}

function StepRow({
	row,
	inputsOf,
	canManage,
	saving,
	onChange,
	onFallback,
}: RowProps) {
	const { spec, fallback } = row
	return (
		<li className="flex flex-wrap items-center gap-x-4 gap-y-2.5 px-[18px] py-3">
			<span className="min-w-0 flex-[1_1_240px]">
				<span className="flex flex-wrap items-center gap-x-2 gap-y-1 text-[14.5px]">
					{spec.label}
					{spec.input ? (
						<InputTag input={spec.input} prefix="Demande :" />
					) : null}
					{row.suggested ? (
						<span className="rounded-sm bg-tile px-1.5 py-px text-[11.5px] font-medium text-foreground/80">
							Suggéré
						</span>
					) : null}
				</span>
				<span className="mt-0.5 block text-[12.5px] text-muted-foreground">
					{spec.description}
				</span>
			</span>
			<span className="grid min-w-0 flex-[0_1_460px] gap-1 max-sm:flex-[1_1_100%]">
				{canManage ? (
					<span className="flex min-w-0 flex-wrap gap-2 sm:flex-nowrap">
						<ModelPicker
							label={`${spec.label}, modèle`}
							groups={row.groups}
							inputsOf={inputsOf}
							value={row.choice}
							source={row.source}
							placeholder={spec.unset ?? 'Choisir un modèle'}
							disabled={saving}
							onChange={(choice) => onChange(spec.key, choice)}
							clear={
								spec.unset === undefined
									? undefined
									: {
											label: spec.unset,
											onClear: () => onChange(spec.key, NO_CHOICE),
										}
							}
						/>
						{fallback ? (
							<ModelPicker
								label={`${spec.label}, modèle de repli`}
								groups={fallback.groups}
								inputsOf={inputsOf}
								value={fallback.choice}
								source={fallback.source}
								placeholder="Aucun repli"
								disabled={saving}
								onChange={(choice) =>
									onFallback(spec.key as FallbackRole, choice)
								}
								clear={{
									label: 'Retirer le modèle de repli',
									onClear: () =>
										onFallback(spec.key as FallbackRole, NO_CHOICE),
								}}
							/>
						) : null}
					</span>
				) : (
					<span className="truncate font-mono text-[13px] text-foreground/80 sm:text-right">
						{row.model ?? spec.unset ?? 'Non choisi'}
					</span>
				)}
				{row.provider || (!canManage && fallback?.choice.model) ? (
					<span
						className={cn(
							'flex flex-wrap gap-x-1.5 text-[12px] text-muted-foreground',
							canManage ? 'px-1' : 'sm:justify-end',
						)}
					>
						{row.provider ? <span>{row.provider}</span> : null}
						{row.account ? <span>· {row.account}</span> : null}
						{row.where ? (
							<>
								<span aria-hidden="true">·</span>
								<span>{row.where}</span>
							</>
						) : null}
						{row.gone ? (
							<span className="text-signal-attention-ink">
								· Compte indisponible{canManage ? ' : choisis-en un autre' : ''}
							</span>
						) : null}
						{fallback?.gone ? (
							<span className="text-signal-attention-ink">
								· Compte du repli indisponible
							</span>
						) : null}
						{canManage && (row.candidates ?? 0) > 1 ? (
							<span>
								· Compte non choisi : Matos choisit parmi {row.candidates}
							</span>
						) : null}
						{row.unavailable ? (
							<span className="text-signal-attention-ink">
								Aucune clé pour ce fournisseur
							</span>
						) : null}
						{row.tokenOnly ? (
							<span className="text-signal-attention-ink">
								· Jeton Claude Code : ne marche pas ici
							</span>
						) : null}
						{row.personal && !row.tokenOnly ? (
							<span>· Personnel : sert seulement ce que tu lances</span>
						) : null}
						{!canManage && fallback?.choice.model ? (
							<span>
								· Repli :{' '}
								<span className="font-mono">{fallback.choice.model}</span>
							</span>
						) : null}
					</span>
				) : null}
			</span>
		</li>
	)
}
