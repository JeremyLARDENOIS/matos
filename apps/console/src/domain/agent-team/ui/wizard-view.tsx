import { Link } from '@tanstack/react-router'
import { LayoutTemplate, type LucideIcon, SquarePen } from 'lucide-react'
import { cloneElement, type ReactElement, type ReactNode, useId } from 'react'
import { InlineAlert } from '#/components/layout/inline-alert'
import { Button } from '#/components/ui/button'
import { Combobox } from '#/components/ui/combobox'
import { FormSelect } from '#/components/ui/form-select'
import type { AgentTemplate } from '#/domain/agent-team/agent-template'
import { DIRECTION, ROLES, WAKE_INTERVALS } from '#/domain/agent-team/constants'
import type { ModelChoiceGroup } from '#/domain/agent-team/model-choice'
import { CTL } from '#/domain/agent-team/ui/field-row'
import { Mascot } from '#/domain/agent-team/ui/mascot'
import { ModelPicker } from '#/domain/agent-team/ui/model-picker'
import { type OptionItem, Options } from '#/domain/agent-team/ui/options'
import { TemplateCatalog } from '#/domain/agent-team/ui/template-catalog'
import {
	type StepperItem,
	WizardStepper,
} from '#/domain/agent-team/ui/wizard-stepper'
import {
	toggled,
	type WizardState,
	type WizardStep,
} from '#/domain/agent-team/wizard'
import type { RepositoriesState } from '#/domain/integrations/hooks/use-github'
import type { InputsOf } from '#/domain/providers/model-inputs'
import { cn } from '#/lib/utils'

export interface WizardSkill {
	slug: string
	name: string
}

interface Props {
	state: WizardState
	reportsOptions: ReadonlyArray<OptionItem>
	connectors: ReadonlyArray<{ slug: string; name: string }>
	connectorsLoading: boolean
	repositories: RepositoriesState
	templates: ReadonlyArray<AgentTemplate>
	templatesStatus: 'pending' | 'error' | 'success'
	models: ReadonlyArray<ModelChoiceGroup>
	inputsOf?: InputsOf
	modelsLoading: boolean
	skills: ReadonlyArray<WizardSkill>
	skillsLoading: boolean
	canAdvance: boolean
	busy: boolean
	error?: string | undefined
	onCancel: () => void
	onChange: (patch: Partial<WizardState>) => void
	onBack: () => void
	onNext: () => void
	onCreate: () => void
}

const TITLES: Readonly<
	Record<WizardStep, (name: string) => { title: string; text: string }>
> = {
	name: () => ({
		title: 'Rencontre ton prochain agent',
		text: 'Commence par un nom.',
	}),
	start: (name) => ({
		title: `Comment veux-tu créer ${name} ?`,
		text: "Tout reste modifiable une fois l'agent créé.",
	}),
	template: (name) => ({
		title: `Choisis un template pour ${name}`,
		text: "Rôle, instructions et compétences sont déjà remplis. L'agent n'a accès à aucun dépôt ni connecteur.",
	}),
	config: (name) => ({
		title: `Configure ${name}`,
		text: 'Seul le nom est obligatoire.',
	}),
}

function Pills({
	legend,
	hint,
	children,
}: {
	legend: string
	hint?: string
	children: ReactNode
}) {
	return (
		<div className="col-span-full grid gap-1 text-xs text-muted-foreground">
			{legend}
			<div className="flex flex-wrap gap-1.5">{children}</div>
			{hint ? <span className="font-normal">{hint}</span> : null}
		</div>
	)
}

function Pill({
	label,
	checked,
	onChange,
}: {
	label: string
	checked: boolean
	onChange: () => void
}) {
	return (
		<label className="inline-flex items-center gap-1.5 rounded-full border bg-background px-[9px] py-[3px] text-xs text-foreground">
			<input type="checkbox" checked={checked} onChange={onChange} />
			{label}
		</label>
	)
}

function Field({
	label,
	hint,
	wide = false,
	children,
}: {
	label: string
	hint?: string | undefined
	wide?: boolean
	children: ReactElement<{ id?: string }>
}) {
	const id = useId()
	return (
		<div
			className={cn(
				'grid content-start gap-1 text-xs text-muted-foreground',
				wide && 'col-span-full',
			)}
		>
			<label htmlFor={id}>{label}</label>
			{cloneElement(children, { id })}
			{hint ? <span>{hint}</span> : null}
		</div>
	)
}

function RepositoryPicker({
	state,
	value,
	onChange,
}: {
	state: RepositoriesState
	value: ReadonlyArray<string>
	onChange: (next: string[]) => void
}) {
	const id = useId()
	return (
		<div className="col-span-full grid gap-1 text-xs text-muted-foreground">
			<label htmlFor={id}>Dépôts GitHub autorisés (aucun par défaut)</label>
			{state.kind === 'not_connected' ? (
				<span className="font-normal">
					GitHub n'est pas connecté à l'organisation.{' '}
					<Link to="/settings/integrations/github" className="text-primary-ink">
						Connecter GitHub
					</Link>
				</span>
			) : state.kind === 'error' ? (
				<span className="font-normal text-signal-danger">
					Impossible de charger les dépôts GitHub.
				</span>
			) : (
				<Combobox
					id={id}
					multiple
					className="font-mono text-xs"
					items={(state.kind === 'ready' ? state.repositories : []).map(
						(repository) => ({
							value: repository.full_name,
							label: repository.full_name,
						}),
					)}
					value={value}
					loading={state.kind === 'loading'}
					onValueChange={onChange}
					placeholder="Choisir des dépôts…"
					emptyText="Aucun dépôt ne correspond"
				/>
			)}
			<span className="font-normal">
				L'agent pourra auditer ces dépôts ou y proposer des changements en pull
				request brouillon.
			</span>
		</div>
	)
}

function StartChoice({
	icon: Icon,
	title,
	description,
	onClick,
}: {
	icon: LucideIcon
	title: string
	description: string
	onClick: () => void
}) {
	const id = useId()
	return (
		<button
			type="button"
			aria-label={title}
			aria-describedby={id}
			onClick={onClick}
			className="squircle flex flex-col items-start gap-2 rounded-xl border bg-background p-4 text-left transition-colors hover:bg-tile focus-visible:outline-2 focus-visible:outline-ring"
		>
			<Icon aria-hidden="true" className="size-5" />
			<b className="text-[15px] font-semibold">{title}</b>
			<span id={id} className="text-[13px] text-muted-foreground">
				{description}
			</span>
		</button>
	)
}

function stepsOf(step: WizardStep): ReadonlyArray<StepperItem<WizardStep>> {
	return [
		{ id: 'name', label: 'Nom' },
		{ id: 'start', label: 'Point de départ' },
		step === 'template'
			? { id: 'template', label: 'Template' }
			: { id: 'config', label: 'Configuration' },
	]
}

function ConfigForm({
	state,
	reportsOptions,
	connectors,
	connectorsLoading,
	repositories,
	models,
	inputsOf,
	modelsLoading,
	skills,
	skillsLoading,
	onChange,
}: Pick<
	Props,
	| 'state'
	| 'reportsOptions'
	| 'connectors'
	| 'connectorsLoading'
	| 'repositories'
	| 'models'
	| 'inputsOf'
	| 'modelsLoading'
	| 'skills'
	| 'skillsLoading'
	| 'onChange'
>) {
	return (
		<div className="mt-3 grid grid-cols-1 gap-x-3.5 gap-y-3.5 sm:grid-cols-2">
			<Field label="Rôle">
				<FormSelect
					className={CTL}
					value={state.role}
					onChange={(event) => onChange({ role: event.target.value })}
				>
					<Options values={ROLES} />
				</FormSelect>
			</Field>
			<Field label="Titre">
				<input
					className={CTL}
					placeholder="ex. Responsable des retours"
					value={state.title}
					onChange={(event) => onChange({ title: event.target.value })}
				/>
			</Field>
			<Field label="Rapporte à">
				<FormSelect
					className={CTL}
					value={state.reports}
					onChange={(event) => onChange({ reports: event.target.value })}
				>
					<Options
						values={[{ value: DIRECTION, label: DIRECTION }, ...reportsOptions]}
					/>
				</FormSelect>
			</Field>
			{modelsLoading || models.length > 0 ? (
				<Field
					label="Modèle"
					hint={
						models.find((group) => group.providerKey === state.providerKey)
							?.label
					}
				>
					<ModelPicker
						label="Modèle"
						groups={models}
						inputsOf={inputsOf}
						value={state}
						placeholder={modelsLoading ? 'Chargement…' : 'Choisir un modèle'}
						disabled={modelsLoading}
						effort={{
							value: state.effort,
							onChange: (effort) => onChange({ effort }),
						}}
						onChange={onChange}
					/>
				</Field>
			) : (
				<div className="grid content-start gap-1 text-xs text-muted-foreground">
					Modèle
					<span className="text-signal-attention-ink">
						Aucun fournisseur connecté. Crée l'agent, tu choisiras ensuite son
						fournisseur et son modèle.
					</span>
				</div>
			)}
			<Field label="Cadence des réveils">
				<FormSelect
					className={CTL}
					value={state.interval}
					onChange={(event) => onChange({ interval: event.target.value })}
				>
					<Options values={WAKE_INTERVALS} />
				</FormSelect>
			</Field>
			<Field label="Instructions de départ (AGENTS.md)" wide>
				<textarea
					className={CTL}
					rows={5}
					placeholder="Mission, périmètre, règles. Tu pourras tout modifier ensuite."
					value={state.instr}
					onChange={(event) => onChange({ instr: event.target.value })}
				/>
			</Field>
			<Field label="Compétences" wide>
				<Combobox
					multiple
					items={skills.map((skill) => ({
						value: skill.slug,
						label: skill.name,
						keywords: skill.slug,
					}))}
					value={state.skills}
					loading={skillsLoading}
					onValueChange={(next) => onChange({ skills: next })}
					placeholder="Rechercher une compétence…"
					emptyText="Aucune compétence ne correspond"
				/>
			</Field>
			<Pills
				legend="Connecteurs autorisés (aucun par défaut)"
				hint="Sans autorisation explicite, l'agent n'a accès à aucun connecteur. Tu pourras en ajouter ensuite."
			>
				{connectorsLoading ? (
					<span className="font-normal">Chargement des connecteurs…</span>
				) : connectors.length === 0 ? (
					<span className="font-normal">
						Aucun connecteur MCP déclaré pour l'instant.
					</span>
				) : (
					connectors.map((connector) => (
						<Pill
							key={connector.slug}
							label={connector.name}
							checked={state.connectors.includes(connector.slug)}
							onChange={() =>
								onChange({
									connectors: toggled(state.connectors, connector.slug),
								})
							}
						/>
					))
				)}
			</Pills>
			<RepositoryPicker
				state={repositories}
				value={state.repositories}
				onChange={(next) => onChange({ repositories: next })}
			/>
		</div>
	)
}

export function WizardView(props: Props) {
	const { state, templates, templatesStatus, canAdvance, busy, onChange } =
		props
	const { step } = state
	const { title, text } = TITLES[step](state.name.trim())
	return (
		<div className="flex min-h-0 flex-1 flex-col">
			<WizardStepper
				items={stepsOf(step)}
				current={step}
				disabled={busy}
				onSelect={(next) => onChange({ step: next })}
			/>
			<div key={step} className="min-h-0 flex-1 overflow-y-auto px-5 pt-4 pb-6">
				<div className="flex flex-col items-center pt-1.5 pb-3.5 text-center">
					<Mascot name={state.name} hue={state.hue} state="idle" />
					<h3 className="mt-1.5 mb-0.5 text-2xl leading-[1.4] font-bold tracking-[-0.02em] [overflow-wrap:anywhere]">
						{title}
					</h3>
					<p className="m-0 text-muted-foreground">{text}</p>
				</div>

				{step === 'name' ? (
					<>
						<label htmlFor="w-name" className="mt-2 mb-1.5 block font-semibold">
							Nom de l'agent
						</label>
						<input
							id="w-name"
							data-initial-focus
							placeholder="ex. Darnold"
							autoComplete="off"
							value={state.name}
							onChange={(event) => onChange({ name: event.target.value })}
							onKeyDown={(event) => {
								if (event.key === 'Enter' && canAdvance) props.onNext()
							}}
							className="h-[38px] w-full rounded-lg border bg-background px-3 text-sm text-foreground focus:border-primary focus:outline-0"
						/>
					</>
				) : null}

				{step === 'start' ? (
					<div className="mt-2 grid gap-3 sm:grid-cols-2">
						<StartChoice
							icon={LayoutTemplate}
							title="Utiliser un template"
							description="Pars d'un agent prêt à l'emploi."
							onClick={() => onChange({ step: 'template' })}
						/>
						<StartChoice
							icon={SquarePen}
							title="From scratch"
							description="Choisis toi-même le rôle, le modèle, les instructions et les accès."
							onClick={() => onChange({ step: 'config', template: '' })}
						/>
					</div>
				) : null}

				{step === 'template' ? (
					<TemplateCatalog
						status={templatesStatus}
						templates={templates}
						selected={state.template}
						onSelect={(template) => onChange({ template })}
					/>
				) : null}

				{step === 'config' ? <ConfigForm {...props} /> : null}
			</div>
			{props.error ? (
				<InlineAlert tone="danger" className="mx-5 mb-3 sm:mx-6">
					{props.error}
				</InlineAlert>
			) : null}
			<div className="flex shrink-0 items-center justify-between border-t border-rail-border px-5 py-3">
				{step === 'name' ? (
					<Button type="button" variant="ghost" onClick={props.onCancel}>
						Annuler
					</Button>
				) : (
					<Button
						type="button"
						variant="ghost"
						disabled={busy}
						onClick={props.onBack}
					>
						← Retour
					</Button>
				)}
				{step === 'name' ? (
					<Button type="button" disabled={!canAdvance} onClick={props.onNext}>
						Continuer →
					</Button>
				) : step === 'start' ? null : (
					<Button
						type="button"
						disabled={!canAdvance || busy}
						onClick={props.onCreate}
					>
						{busy ? 'Création…' : "Créer l'agent"}
					</Button>
				)}
			</div>
		</div>
	)
}
