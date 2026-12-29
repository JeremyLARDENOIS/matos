import { Link } from '@tanstack/react-router'
import type { ReactNode } from 'react'
import { FormSelect } from '#/components/ui/form-select'
import { Textarea } from '#/components/ui/textarea'
import type { AgentForm } from '#/domain/agent-team/agent-config'
import { DIRECTION, EFFORT_AUTO, ROLES } from '#/domain/agent-team/constants'
import type { Harness } from '#/domain/agent-team/harness'
import {
	currentProviderLabel,
	modelChoiceGroups,
} from '#/domain/agent-team/model-choice'
import { CTL, FieldRow, Note } from '#/domain/agent-team/ui/field-row'
import { ModelPicker } from '#/domain/agent-team/ui/model-picker'
import { type OptionItem, Options } from '#/domain/agent-team/ui/options'
import { DetailSection } from '#/domain/agent-team/ui/panel'
import { Toggle } from '#/domain/agent-team/ui/toggle'
import type { ProviderList } from '#/domain/providers/hooks/use-provider-list'
import type { InputsOf } from '#/domain/providers/model-inputs'
import { cn } from '#/lib/utils'

const DESCRIPTION_MAX = 5000

const NO_FALLBACK = {
	fallbackProviderKey: '',
	fallbackModel: '',
	fallbackEffort: EFFORT_AUTO,
}

interface Props {
	form: AgentForm
	harnesses: ReadonlyArray<Harness>
	providers: ProviderList
	missingProvider?: boolean
	reportsOptions: ReadonlyArray<OptionItem>
	/** Les choix du runner, « Automatique » en tête. */
	runnerOptions: ReadonlyArray<OptionItem>
	inputsOf?: InputsOf
	onChange: (patch: Partial<AgentForm>) => void
}

function Select({
	label,
	hint,
	value,
	values,
	onChange,
}: {
	label: string
	hint?: string
	value: string
	values: ReadonlyArray<string | OptionItem>
	onChange: (value: string) => void
}) {
	return (
		<FieldRow label={label} hint={hint}>
			<FormSelect
				aria-label={label}
				className={CTL}
				value={value}
				onChange={(event) => onChange(event.target.value)}
			>
				<Options values={values} />
			</FormSelect>
		</FieldRow>
	)
}

function Text({
	label,
	hint,
	value,
	placeholder,
	type,
	onChange,
}: {
	label: string
	hint?: string
	value: string
	placeholder?: string
	type?: string
	onChange: (value: string) => void
}) {
	return (
		<FieldRow label={label} hint={hint}>
			<input
				aria-label={label}
				className={CTL}
				type={type}
				min={type === 'number' ? 1 : undefined}
				placeholder={placeholder}
				value={value}
				onChange={(event) => onChange(event.target.value)}
			/>
		</FieldRow>
	)
}

function Switched({
	label,
	hint,
	checked,
	onChange,
}: {
	label: string
	hint: string
	checked: boolean
	onChange: (checked: boolean) => void
}) {
	return (
		<FieldRow label={label} hint={hint}>
			<Toggle label={label} checked={checked} onChange={onChange} />
		</FieldRow>
	)
}

export function RuntimeTab({
	form,
	harnesses,
	providers,
	missingProvider = false,
	reportsOptions,
	runnerOptions,
	inputsOf,
	onChange,
}: Props): ReactNode {
	const models = modelChoiceGroups(harnesses, providers.providers)
	const chosen = providers.providers.filter(
		({ id }) => id === form.providerKey || id === form.fallbackProviderKey,
	)
	const tokensOnly =
		chosen.length > 0 && chosen.every(({ type }) => type === 'claude_code')
	const fallback = {
		model: form.fallbackModel,
		providerKey: form.fallbackProviderKey,
	}
	const fallbackModels = models
		.map((group) =>
			group.providerKey === form.providerKey
				? {
						...group,
						models: group.models.filter((model) => model !== form.model),
					}
				: group,
		)
		.filter((group) => group.models.length > 0)
	const sameProvider =
		fallback.model !== '' && fallback.providerKey === form.providerKey
	const choose = (change: Partial<AgentForm>) =>
		onChange(
			change.providerKey &&
				change.providerKey === fallback.providerKey &&
				change.model === fallback.model
				? { ...change, ...NO_FALLBACK }
				: change,
		)
	return (
		<>
			<DetailSection title="Identité de l'agent" flush>
				<Text
					label="Nom"
					hint="Affiché partout dans Matos."
					value={form.name}
					onChange={(name) => onChange({ name })}
				/>
				<FieldRow
					label="Description"
					hint="Ce que fait l'agent. Son responsable la lit pour choisir à qui déléguer."
				>
					<Textarea
						aria-label="Description"
						className={cn(CTL, 'min-h-0')}
						rows={2}
						maxRows={8}
						maxLength={DESCRIPTION_MAX}
						value={form.description}
						onChange={(event) => onChange({ description: event.target.value })}
					/>
				</FieldRow>
				<Text
					label="Titre"
					hint="Affiché à droite du nom, dans la vue d'ensemble."
					value={form.title}
					onChange={(title) => onChange({ title })}
				/>
				<Select
					label="Rôle"
					hint="Son métier. Sans instructions, l'agent ne connaît que son nom et son rôle."
					value={form.role}
					values={ROLES.includes(form.role) ? ROLES : [form.role, ...ROLES]}
					onChange={(role) => onChange({ role })}
				/>
				<Select
					label="Rapporte à"
					hint="Responsable qui peut lui confier des sous-tâches, s'il a le droit de déléguer."
					value={form.reports}
					values={[{ value: DIRECTION, label: DIRECTION }, ...reportsOptions]}
					onChange={(reports) => onChange({ reports })}
				/>
			</DetailSection>
			<DetailSection title="Modèle" flush>
				{missingProvider && !providers.loading ? (
					<p className="m-0 border-b bg-signal-attention-soft px-4 py-2.5 font-medium text-signal-attention-ink">
						{models.length > 0 ? (
							"Fournisseur à choisir : sélectionne un modèle chez l'un de tes fournisseurs."
						) : (
							<>
								Aucun fournisseur disponible.{' '}
								<Link to="/settings/providers" className="underline">
									Ajouter un fournisseur
								</Link>
							</>
						)}
					</p>
				) : null}
				<FieldRow
					label="Modèle"
					hint={currentProviderLabel(form.providerKey, providers)}
				>
					<ModelPicker
						label="Modèle"
						groups={models}
						inputsOf={inputsOf}
						value={form}
						placeholder="Choisir un modèle"
						effort={{
							value: form.effort,
							onChange: (effort) => onChange({ effort }),
						}}
						onChange={choose}
					/>
				</FieldRow>
				<FieldRow
					label="Modèle de repli"
					hint={
						sameProvider
							? "Même fournisseur : ne sert à rien s'il est en panne ou si sa clé est refusée"
							: fallback.model
								? currentProviderLabel(fallback.providerKey, providers)
								: 'Sans repli, la tâche échoue si le fournisseur ne répond pas'
					}
				>
					<ModelPicker
						label="Modèle de repli"
						groups={fallbackModels}
						inputsOf={inputsOf}
						value={fallback}
						placeholder="Aucun"
						disabled={!form.providerKey}
						effort={{
							value: form.fallbackEffort,
							disabled: !fallback.model,
							onChange: (fallbackEffort) => onChange({ fallbackEffort }),
						}}
						onChange={(choice) =>
							onChange({
								fallbackModel: choice.model,
								fallbackProviderKey: choice.providerKey,
							})
						}
						clear={{
							label: 'Retirer le modèle de repli',
							onClear: () => onChange(NO_FALLBACK),
						}}
					/>
				</FieldRow>
				{tokensOnly ? (
					<p className="m-0 border-t px-4 py-2.5 text-muted-foreground">
						Un jeton Claude Code sert seulement les tâches liées à un dépôt.
						Pour les autres, choisis un modèle de repli avec une clé API.
					</p>
				) : null}
				<p className="m-0 border-t px-4 py-2.5 text-muted-foreground">
					Avec un fournisseur personnel, seule la personne qui l'a ajouté peut
					lancer l'agent.{' '}
					<Link to="/settings/providers" className="text-primary-ink underline">
						Gérer les fournisseurs
					</Link>
				</p>
			</DetailSection>
			<DetailSection title="Runner" flush>
				<Select
					label="Runner"
					hint="Où l'agent travaille sur un dépôt"
					value={form.runner}
					values={runnerOptions}
					onChange={(runner) => onChange({ runner })}
				/>
				<p className="m-0 border-t px-6 py-4 text-muted-foreground">
					Avec un runner, l'agent exécute Claude Code ou Codex sur cette
					machine, avec ses connexions. En automatique, le seul runner en ligne
					prend la tâche ; s'il y en a plusieurs, choisissez-en un. Une tâche
					déjà commencée reste sur son runner.{' '}
					<Link to="/runners" className="text-primary underline">
						Voir les runners
					</Link>
				</p>
			</DetailSection>
			<DetailSection title="Configuration" flush>
				<Select
					label="Moteur d'exécution"
					hint="Programme qui pilote l'agent : ACP (protocole commun) ou Claude CLI."
					value={form.engine}
					values={['ACP', 'Claude CLI']}
					onChange={(engine) => onChange({ engine })}
				/>
				<Switched
					label="Activer Chrome"
					hint="Donne à l'agent un navigateur pour lire des pages web."
					checked={form.chrome}
					onChange={(chrome) => onChange({ chrome })}
				/>
				<Switched
					label="Ignorer les permissions"
					hint="L'agent agit sans demander d'accord. Pour environnements isolés."
					checked={form.skip}
					onChange={(skip) => onChange({ skip })}
				/>
				<Text
					label="Tours max par run"
					hint="Nombre de réponses du modèle avant l'arrêt, même sans avoir fini."
					type="number"
					placeholder="Par défaut"
					value={form.turns}
					onChange={(turns) => onChange({ turns })}
				/>
				<Note>
					Ces quatre réglages sont enregistrés, mais les exécutions ne les
					appliquent pas encore.
				</Note>
			</DetailSection>
			<DetailSection title="Politique d'exécution" flush>
				<Switched
					label="Réveil sur intervalle"
					hint="Heartbeat planifié"
					checked={form.hb}
					onChange={(hb) => onChange({ hb })}
				/>
				<Select
					label="Intervalle"
					value={form.interval}
					values={['15 min', '1 h', '6 h', '24 h']}
					onChange={(interval) => onChange({ interval })}
				/>
			</DetailSection>
		</>
	)
}
