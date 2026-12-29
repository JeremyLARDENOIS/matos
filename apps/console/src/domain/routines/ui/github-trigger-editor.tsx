import { type FormEvent, useId, useState } from 'react'
import { InlineAlert } from '#/components/layout/inline-alert'
import { Button } from '#/components/ui/button'
import {
	BRANCH_MAX,
	COMMAND_MAX,
	GITHUB_EVENT_OPTIONS,
	type GithubDraft,
	githubError,
	LABEL_MAX,
	takesLabel,
	takesPullRequestFilters,
	toggleRepository,
} from '#/domain/routines/github'
import { SelectField } from '#/domain/routines/ui/select-field'
import { CTL, Fr, Sw } from '#/domain/sources/ui/kit'
import { cn } from '#/lib/utils'

const MONO = 'font-mono text-[11.5px]'

interface Props {
	initial: GithubDraft
	/** Dépôts de l'installation ; `null` tant qu'ils ne sont pas connus. */
	repositories: ReadonlyArray<string> | null
	submitLabel: string
	pending: boolean
	error: string | null
	onSubmit: (draft: GithubDraft) => void
	onCancel: () => void
}

function RepositoryPicker({
	available,
	selected,
	onChange,
}: {
	available: ReadonlyArray<string> | null
	selected: ReadonlyArray<string>
	onChange: (next: string[]) => void
}) {
	const prefix = useId()
	const known = new Set((available ?? []).map((n) => n.toLowerCase()))
	const names = [
		...(available ?? []),
		...selected.filter((n) => !known.has(n.toLowerCase())),
	]
	if (names.length === 0)
		return (
			<span className="text-muted-foreground">
				{available === null
					? 'Chargement des dépôts…'
					: "Aucun dépôt visible : la routine écoute tous les dépôts autorisés pour l'agent."}
			</span>
		)
	const isSelected = (name: string) =>
		selected.some((n) => n.toLowerCase() === name.toLowerCase())
	return (
		<fieldset className="m-0 grid max-h-48 min-w-0 gap-1 overflow-y-auto border-0 p-0">
			<legend className="sr-only">Dépôts</legend>
			{names.map((name, index) => (
				<label
					key={name}
					htmlFor={`${prefix}-${index}`}
					className="inline-flex cursor-pointer items-center gap-2 text-[12.5px]"
				>
					<input
						id={`${prefix}-${index}`}
						type="checkbox"
						checked={isSelected(name)}
						onChange={() => onChange(toggleRepository(selected, name))}
					/>
					<span className={MONO}>{name}</span>
				</label>
			))}
		</fieldset>
	)
}

export function GithubTriggerEditor({
	initial,
	repositories,
	submitLabel,
	pending,
	error,
	onSubmit,
	onCancel,
}: Props) {
	const ids = useId()
	const [draft, setDraft] = useState(initial)
	const [invalid, setInvalid] = useState<string | null>(null)
	const patch = (next: Partial<GithubDraft>) =>
		setDraft((d) => ({ ...d, ...next }))
	const submit = (event: FormEvent) => {
		event.preventDefault()
		const problem = githubError(draft)
		setInvalid(problem)
		if (!problem) onSubmit(draft)
	}
	const labeled = draft.event === 'labeled'
	return (
		<form aria-label="Déclencheur GitHub" onSubmit={submit} noValidate>
			<SelectField
				label="Événement"
				value={draft.event}
				options={GITHUB_EVENT_OPTIONS}
				onChange={(event) => patch({ event })}
				hint="Seuls les membres et collaborateurs du dépôt déclenchent une PR, une issue ou une commande."
			/>
			{takesLabel(draft.event) ? (
				<Fr
					label={
						<label htmlFor={`${ids}-label`}>
							{labeled ? 'Label' : 'Seulement avec le label'}
						</label>
					}
					hint={
						labeled
							? 'Le passage part quand ce label est ajouté.'
							: 'Vide : toutes les PR ou issues.'
					}
				>
					<input
						id={`${ids}-label`}
						className={CTL}
						maxLength={LABEL_MAX}
						placeholder={labeled ? 'matos' : 'facultatif'}
						value={draft.label}
						onChange={(e) => patch({ label: e.target.value })}
					/>
				</Fr>
			) : (
				<Fr
					label={<label htmlFor={`${ids}-command`}>Commande</label>}
					hint="Le commentaire doit commencer par cette commande."
				>
					<input
						id={`${ids}-command`}
						className={cn(CTL, MONO)}
						maxLength={COMMAND_MAX}
						value={draft.command}
						onChange={(e) => patch({ command: e.target.value })}
					/>
				</Fr>
			)}
			<Fr label="Dépôts" hint="Aucun coché : tous les dépôts autorisés.">
				<RepositoryPicker
					available={repositories}
					selected={draft.repositories}
					onChange={(next) => patch({ repositories: next })}
				/>
			</Fr>
			{takesPullRequestFilters(draft.event) ? (
				<>
					<Fr
						label={<label htmlFor={`${ids}-branch`}>Branche cible</label>}
						hint="Pull requests seulement. Vide : toutes les branches."
					>
						<input
							id={`${ids}-branch`}
							className={cn(CTL, MONO)}
							maxLength={BRANCH_MAX}
							placeholder="main"
							value={draft.baseBranch}
							onChange={(e) => patch({ baseBranch: e.target.value })}
						/>
					</Fr>
					<Fr label="Ignorer les brouillons" hint="Pull requests seulement.">
						<Sw
							aria-label="Ignorer les brouillons"
							checked={draft.skipDrafts}
							onCheckedChange={(skipDrafts) => patch({ skipDrafts })}
						/>
					</Fr>
				</>
			) : null}
			<Fr
				label="Répondre sur GitHub"
				hint="À la fin du passage, l'agent commente l'issue ou la PR avec son résultat."
			>
				<Sw
					aria-label="Répondre sur GitHub"
					checked={draft.reply}
					onCheckedChange={(reply) => patch({ reply })}
				/>
			</Fr>
			<div className="grid gap-2 border-t px-3 py-2">
				{invalid || error ? (
					<InlineAlert tone="danger">{invalid ?? error}</InlineAlert>
				) : null}
				<div className="flex justify-end gap-2">
					<Button type="button" size="sm" variant="outline" onClick={onCancel}>
						Annuler
					</Button>
					<Button type="submit" size="sm" disabled={pending}>
						{pending ? 'Enregistrement…' : submitLabel}
					</Button>
				</div>
			</div>
		</form>
	)
}
