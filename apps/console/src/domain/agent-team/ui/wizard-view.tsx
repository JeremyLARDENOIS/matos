import { Link } from '@tanstack/react-router'
import { cloneElement, type ReactElement, type ReactNode, useId } from 'react'
import { Button } from '#/components/ui/button'
import { Combobox } from '#/components/ui/combobox'
import { FormSelect } from '#/components/ui/form-select'
import {
	DIRECTION,
	EFFORTS,
	ROLES,
	WAKE_INTERVALS,
} from '#/domain/agent-team/constants'
import {
	type Harness,
	KEY_PLACEHOLDERS,
	type KeySource,
	keySourceLabel,
	PROVIDER_NAMES,
} from '#/domain/agent-team/harness'
import { AdapterChip } from '#/domain/agent-team/ui/adapter-chip'
import { CTL } from '#/domain/agent-team/ui/field-row'
import { Mascot } from '#/domain/agent-team/ui/mascot'
import { type OptionItem, Options } from '#/domain/agent-team/ui/options'
import {
	toggled,
	WIZARD_LAST_STEP,
	type WizardState,
} from '#/domain/agent-team/wizard'
import type { RepositoriesState } from '#/domain/integrations/hooks/use-github'
import { cn } from '#/lib/utils'

const STEPS = ['Connexion', 'Configuration', 'Confirmation'] as const

const NEXT_LABEL = [
	"Choisir l'adaptateur →",
	"Configurer l'agent →",
	'Connecter →',
	'Continuer →',
] as const

const CHOICE = 'rounded-[9px] border bg-background hover:border-faint'
const CHOICE_ON =
	'border-primary bg-[color-mix(in_srgb,var(--primary)_10%,var(--background))] hover:border-primary'

interface Props {
	state: WizardState
	reportsOptions: ReadonlyArray<OptionItem>
	connectors: ReadonlyArray<{ slug: string; name: string }>
	connectorsLoading: boolean
	repositories: RepositoriesState
	harnesses: ReadonlyArray<Harness>
	harnessesStatus: 'pending' | 'error' | 'success'
	keySource: KeySource
	/** Slugs proposés : catalogue des compétences et sélection courante. */
	skillOptions: ReadonlyArray<string>
	canAdvance: boolean
	onChange: (patch: Partial<WizardState>) => void
	onBack: () => void
	onNext: () => void
	onCreate: () => void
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
	children,
}: {
	label: string
	children: ReactElement<{ id?: string }>
}) {
	const id = useId()
	return (
		<div className="grid gap-1 text-xs text-muted-foreground">
			<label htmlFor={id}>{label}</label>
			{cloneElement(children, { id })}
		</div>
	)
}

function Recap({
	state,
	connectors,
	reportsOptions,
	harness,
	keySource,
}: Pick<Props, 'state' | 'connectors' | 'reportsOptions' | 'keySource'> & {
	harness: Harness | undefined
}) {
	const rows: ReadonlyArray<readonly [string, string]> = [
		['Nom', state.name.trim()],
		['Adaptateur', harness?.name ?? state.adapter],
		['Connexion', keySourceLabel(keySource, state.key.trim().length > 0)],
		['Rôle', state.role + (state.title ? ` · ${state.title}` : '')],
		[
			'Rapporte à',
			reportsOptions.find((o) => o.value === state.reports)?.label ?? DIRECTION,
		],
		['Modèle', `${state.model} · effort ${state.effort.toLowerCase()}`],
		[
			'Réveils',
			state.interval === 'Manuelle'
				? 'Manuels'
				: `Toutes les ${state.interval}`,
		],
		['Compétences', `${state.skills.length} activées`],
		[
			'Connecteurs',
			state.connectors.length
				? state.connectors
						.map(
							(slug) => connectors.find((c) => c.slug === slug)?.name ?? slug,
						)
						.join(', ')
				: 'Aucun (accès refusé)',
		],
		[
			'Dépôts GitHub',
			state.repositories.length ? state.repositories.join(', ') : 'Aucun',
		],
	]
	return (
		<div className="overflow-hidden rounded-lg border bg-background">
			{rows.map(([label, value]) => (
				<div
					key={label}
					className="grid min-w-0 grid-cols-[180px_minmax(0,1fr)] items-center gap-2.5 border-t px-3 py-2 first:border-t-0"
				>
					<span className="text-muted-foreground">{label}</span>
					<span>{value}</span>
				</div>
			))}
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
					<Link to="/settings/integrations/github" className="text-primary">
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

function Footer({ children }: { children: ReactNode }) {
	return (
		<div className="mt-[18px] -mx-[22px] flex items-center justify-between border-t px-[22px] py-3">
			{children}
		</div>
	)
}

export function WizardView({
	state,
	reportsOptions,
	connectors,
	connectorsLoading,
	repositories,
	harnesses,
	harnessesStatus,
	keySource,
	skillOptions,
	canAdvance,
	onChange,
	onBack,
	onNext,
	onCreate,
}: Props) {
	const { step } = state
	const name = state.name.trim()
	const harness = harnesses.find((h) => h.id === state.adapter)
	const provider = harness ? PROVIDER_NAMES[harness.provider] : ''

	const backButton =
		step === 0 ? (
			<Button asChild variant="ghost">
				<Link to="/agents">Annuler</Link>
			</Button>
		) : (
			<Button type="button" variant="ghost" onClick={onBack}>
				← Retour
			</Button>
		)
	const nextButton =
		step === WIZARD_LAST_STEP ? (
			<Button type="button" onClick={onCreate}>
				Créer l'agent
			</Button>
		) : (
			<Button type="button" disabled={!canAdvance} onClick={onNext}>
				{NEXT_LABEL[step]}
			</Button>
		)
	const footer = (
		<Footer>
			{backButton}
			{nextButton}
		</Footer>
	)

	if (step <= 1) {
		return (
			<div className="mx-auto mt-[2vh] w-full max-w-[760px]">
				<div className="rounded-xl border bg-card px-[22px] pt-4 pb-0">
					<ol
						aria-label="Étapes de création"
						className="m-0 flex list-none items-center gap-2 p-0 text-xs text-faint"
					>
						<li
							aria-current={step === 0 ? 'step' : undefined}
							className={cn(step === 0 && 'font-semibold text-foreground')}
						>
							1. Nom
						</li>
						<li aria-hidden="true">›</li>
						<li
							aria-current={step === 1 ? 'step' : undefined}
							className={cn(step === 1 && 'font-semibold text-foreground')}
						>
							2. Adaptateur
						</li>
					</ol>
					<div className="flex flex-col items-center pt-1.5 pb-3.5 text-center">
						<Mascot name={state.name} state="idle" />
						<h1 className="leading-[1.4] mt-1.5 mb-0.5 text-2xl font-bold tracking-[-0.02em]">
							{step === 0
								? 'Rencontre ton prochain agent'
								: 'Choisis un adaptateur'}
						</h1>
						<p className="m-0 text-muted-foreground">
							{step === 0
								? 'Commence par un nom. Fais-en le tien.'
								: `Comment ${name} doit-il travailler ?`}
						</p>
					</div>
					{step === 0 ? (
						<>
							<label
								htmlFor="w-name"
								className="mt-2 mb-1.5 block font-semibold"
							>
								Nom de l'agent
							</label>
							<input
								id="w-name"
								placeholder="ex. Darnold"
								autoComplete="off"
								value={state.name}
								onChange={(event) => onChange({ name: event.target.value })}
								className="h-[38px] w-full rounded-lg border bg-background px-3 text-sm text-foreground focus:border-primary focus:outline-0"
							/>
						</>
					) : (
						<div className="mt-3 grid grid-cols-[repeat(auto-fill,minmax(150px,1fr))] gap-2">
							{harnessesStatus === 'pending' ? (
								<p className="col-span-full m-0 text-muted-foreground">
									Chargement des adaptateurs…
								</p>
							) : harnessesStatus === 'error' ? (
								<p
									role="alert"
									className="col-span-full m-0 text-signal-danger"
								>
									Impossible de charger les adaptateurs.
								</p>
							) : (
								harnesses.map((item) => (
									<button
										key={item.id}
										type="button"
										aria-label={item.name}
										aria-pressed={state.adapter === item.id}
										onClick={() =>
											onChange({
												adapter: item.id,
												model: item.default_model,
												key: '',
											})
										}
										className={cn(
											CHOICE,
											'flex flex-col items-center gap-[7px] px-2 py-3.5 font-medium',
											state.adapter === item.id && CHOICE_ON,
										)}
									>
										<AdapterChip adapter={item.id} />
										{item.name}
										<small className="font-normal text-muted-foreground">
											{PROVIDER_NAMES[item.provider]}
										</small>
									</button>
								))
							)}
						</div>
					)}
					{footer}
				</div>
			</div>
		)
	}

	return (
		<div className="mx-auto mt-[2vh] grid w-full max-w-[880px] grid-cols-[200px_minmax(0,1fr)] gap-7">
			<aside>
				<div className="mb-[18px] flex items-center gap-3">
					<Mascot
						name={state.name}
						state="idle"
						className="h-[72px] w-[85px] shrink-0"
					/>
					<div>
						<b className="block text-lg">{state.name}</b>
						<span className="flex items-center gap-1.5 text-xs text-muted-foreground">
							<AdapterChip adapter={state.adapter} />
							{harness?.name ?? state.adapter}
						</span>
					</div>
				</div>
				<ol aria-label="Étapes de création" className="m-0 list-none p-0">
					{STEPS.map((label, index) => {
						const at = index + 2
						return (
							<li
								key={label}
								aria-current={at === step ? 'step' : undefined}
								className={cn(
									'flex h-9 items-center gap-2.5 rounded-lg px-2.5 text-faint',
									at === step && 'bg-secondary font-medium text-foreground',
								)}
							>
								<i
									className={cn(
										'grid size-5 place-items-center rounded-full border text-[11px] font-medium not-italic',
										at === step &&
											'border-foreground bg-foreground text-background',
										at < step &&
											'border-signal-success bg-signal-success text-white',
									)}
								>
									{at < step ? '✓' : index + 1}
								</i>
								{label}
							</li>
						)
					})}
				</ol>
			</aside>
			<div className="rounded-xl border bg-card px-[22px] pt-4 pb-0">
				{step === 2 && harness ? (
					<>
						<h1 className="leading-[1.4] mt-1.5 mb-1 text-center text-[22px] font-bold">
							Clé {provider}
						</h1>
						{keySource.kind === 'loading' ? (
							<p className="m-0 text-muted-foreground">
								Recherche de ta clé {provider}…
							</p>
						) : keySource.kind === 'personal' ? (
							<p className="m-0 text-muted-foreground">
								Ta clé personnelle ({keySource.preview}) sera utilisée pour
								exécuter {name}. Rien à saisir.
							</p>
						) : keySource.kind === 'organization' ? (
							<p className="m-0 text-muted-foreground">
								La clé de l'organisation sera utilisée pour exécuter {name}.
								Rien à saisir.
							</p>
						) : (
							<>
								<p className="m-0 mb-2 text-muted-foreground">
									{keySource.kind === 'organization-unknown'
										? `La clé de l'organisation sera utilisée si elle existe. Tu peux aussi renseigner ta propre clé ${provider}.`
										: `Aucune clé ${provider} n'est configurée. Renseigne la tienne, elle sera enregistrée comme clé personnelle.`}
								</p>
								<Field label={`Clé API ${provider}`}>
									<input
										className={CTL}
										type="password"
										placeholder={KEY_PLACEHOLDERS[harness.provider]}
										autoComplete="off"
										value={state.key}
										onChange={(event) => onChange({ key: event.target.value })}
									/>
								</Field>
							</>
						)}
						<p className="m-0 mt-2 text-xs text-muted-foreground">
							<Link to="/providers" className="text-primary underline">
								Gérer mes fournisseurs
							</Link>
						</p>
					</>
				) : null}

				{step === 3 ? (
					<>
						<h1 className="leading-[1.4] mt-1.5 mb-0.5 text-center text-[22px] font-bold">
							Configurer {name}
						</h1>
						<div className="mt-3 grid grid-cols-2 gap-x-3.5 gap-y-2.5">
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
									onChange={(event) =>
										onChange({ reports: event.target.value })
									}
								>
									<Options
										values={[
											{ value: DIRECTION, label: DIRECTION },
											...reportsOptions,
										]}
									/>
								</FormSelect>
							</Field>
							<Field label="Modèle">
								<FormSelect
									className={CTL}
									value={state.model}
									onChange={(event) => onChange({ model: event.target.value })}
								>
									<Options values={harness?.models ?? [state.model]} />
								</FormSelect>
							</Field>
							<Field label="Effort de réflexion">
								<FormSelect
									className={CTL}
									value={state.effort}
									onChange={(event) => onChange({ effort: event.target.value })}
								>
									<Options values={EFFORTS} />
								</FormSelect>
							</Field>
							<Field label="Cadence des réveils">
								<FormSelect
									className={CTL}
									value={state.interval}
									onChange={(event) =>
										onChange({ interval: event.target.value })
									}
								>
									<Options values={WAKE_INTERVALS} />
								</FormSelect>
							</Field>
							<label className="col-span-full grid gap-1 text-xs text-muted-foreground">
								Instructions de départ (AGENTS.md)
								<textarea
									className={CTL}
									rows={4}
									placeholder="Mission, périmètre, règles. Tu pourras tout modifier ensuite."
									value={state.instr}
									onChange={(event) => onChange({ instr: event.target.value })}
								/>
							</label>
							<Pills legend="Compétences">
								{skillOptions.map((skill) => (
									<Pill
										key={skill}
										label={skill}
										checked={state.skills.includes(skill)}
										onChange={() =>
											onChange({ skills: toggled(state.skills, skill) })
										}
									/>
								))}
							</Pills>
							<Pills
								legend="Connecteurs autorisés (aucun par défaut)"
								hint="Sans autorisation explicite, l'agent n'a accès à aucun connecteur. Tu pourras en ajouter ensuite."
							>
								{connectorsLoading ? (
									<span className="font-normal">
										Chargement des connecteurs…
									</span>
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
					</>
				) : null}

				{step === WIZARD_LAST_STEP ? (
					<>
						<h1 className="leading-[1.4] mt-1.5 mb-2.5 text-center text-[22px] font-bold">
							Tout est prêt
						</h1>
						<Recap
							state={state}
							connectors={connectors}
							reportsOptions={reportsOptions}
							harness={harness}
							keySource={keySource}
						/>
					</>
				) : null}
				{footer}
			</div>
		</div>
	)
}
