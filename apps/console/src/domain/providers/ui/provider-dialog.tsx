import { type FormEvent, useId, useState } from 'react'
import { InlineAlert } from '#/components/layout/inline-alert'
import { Button } from '#/components/ui/button'
import {
	Dialog,
	DialogContent,
	DialogDescription,
	DialogFooter,
	DialogHeader,
	DialogTitle,
} from '#/components/ui/dialog'
import { RadioGroup, RadioGroupItem } from '#/components/ui/radio-group'
import {
	draftOf,
	emptyDraft,
	PROVIDER_TYPES,
	type Provider,
	type ProviderDraft,
	type ProviderScope,
	type ProviderTypeId,
	providerType,
	validateDraft,
	validateEdit,
} from '#/domain/providers/model'
import { ProviderLogo } from '#/domain/providers/ui/provider-logo'

export type ProviderDialogTarget =
	| { mode: 'add'; scopes: ReadonlyArray<ProviderScope> }
	| { mode: 'edit'; provider: Provider; askPriority: boolean }

interface Props {
	target: ProviderDialogTarget | null
	pending: boolean
	error: string | null
	onSubmit: (target: ProviderDialogTarget, draft: ProviderDraft) => void
	onClose: () => void
}

const CONTROL =
	'rounded-sm border bg-background px-[9px] py-1.5 text-[13px] text-foreground outline-none focus-visible:border-primary'
const LABEL = 'grid gap-1 text-xs text-muted-foreground'
const TILE =
	'rounded-md border px-3 py-2.5 squircle has-[[data-state=checked]]:border-primary has-[[data-state=checked]]:bg-tile'

const SCOPE_CHOICES: Readonly<
	Record<ProviderScope, { label: string; description: string }>
> = {
	organization: {
		label: 'Organisation',
		description: 'Utilisable par tout le monde.',
	},
	personal: {
		label: 'Personnel',
		description: 'Seulement pour les tâches que tu lances.',
	},
}

export function ProviderDialog({ target, onClose, ...rest }: Props) {
	return (
		<Dialog
			open={target !== null}
			onOpenChange={(next) => (next ? null : onClose())}
		>
			<DialogContent aria-describedby={undefined}>
				{target ? (
					<ProviderForm target={target} onClose={onClose} {...rest} />
				) : null}
			</DialogContent>
		</Dialog>
	)
}

function ProviderForm({
	target,
	pending,
	error,
	onSubmit,
	onClose,
}: Omit<Props, 'target'> & { target: ProviderDialogTarget }) {
	const id = useId()
	const [draft, setDraft] = useState<ProviderDraft>(() =>
		target.mode === 'edit'
			? draftOf(target.provider)
			: emptyDraft(target.scopes[0] ?? 'personal'),
	)
	const [invalid, setInvalid] = useState<string | null>(null)
	const adding = target.mode === 'add'
	const type = providerType(draft.type)
	const patch = (change: Partial<ProviderDraft>) =>
		setDraft((current) => ({ ...current, ...change }))

	const submit = (event: FormEvent) => {
		event.preventDefault()
		const problem = adding ? validateDraft(draft) : validateEdit(draft)
		setInvalid(problem)
		if (!problem) onSubmit(target, draft)
	}

	const title = adding ? 'Ajouter un fournisseur' : 'Modifier le fournisseur'
	return (
		<form onSubmit={submit} aria-label={title} className="grid gap-4">
			<DialogHeader>
				<DialogTitle>{title}</DialogTitle>
				<DialogDescription>
					{adding
						? 'La clé est chiffrée et ne sera plus jamais affichée.'
						: 'Pour changer la clé, ajoute un nouveau fournisseur.'}
				</DialogDescription>
			</DialogHeader>
			{invalid || error ? (
				<InlineAlert tone="danger">{invalid ?? error}</InlineAlert>
			) : null}
			{adding ? (
				<div className="grid gap-1.5">
					<span id={`${id}-type`} className="text-xs text-muted-foreground">
						Type
					</span>
					<RadioGroup
						aria-labelledby={`${id}-type`}
						value={draft.type}
						onValueChange={(value) => patch({ type: value as ProviderTypeId })}
						className="sm:grid-cols-2"
					>
						{PROVIDER_TYPES.map((option) => (
							<RadioGroupItem
								key={option.id}
								value={option.id}
								className={TILE}
								label={
									<span className="flex items-center gap-2">
										<ProviderLogo type={option.id} />
										{option.name}
									</span>
								}
							/>
						))}
					</RadioGroup>
				</div>
			) : null}
			<label className={LABEL}>
				Nom
				<input
					value={draft.name}
					maxLength={100}
					placeholder="ex. Équipe produit"
					onChange={(event) => patch({ name: event.target.value })}
					className={CONTROL}
				/>
			</label>
			{adding && type.needsBaseUrl ? (
				<div className={LABEL}>
					<label htmlFor={`${id}-url`}>URL de base</label>
					<input
						id={`${id}-url`}
						value={draft.baseUrl}
						placeholder="https://…/v1"
						aria-describedby={`${id}-url-help`}
						onChange={(event) => patch({ baseUrl: event.target.value })}
						className={CONTROL}
					/>
					<span id={`${id}-url-help`} className="break-all">
						{type.baseUrlHelp}
					</span>
				</div>
			) : null}
			{adding ? (
				<div className={LABEL}>
					<label htmlFor={`${id}-secret`}>{type.secretLabel}</label>
					<input
						id={`${id}-secret`}
						type="password"
						autoComplete="off"
						spellCheck={false}
						value={draft.secret}
						aria-describedby={type.secretHelp ? `${id}-secret-help` : undefined}
						onChange={(event) => patch({ secret: event.target.value })}
						className={CONTROL}
					/>
					{type.secretHelp ? (
						<span id={`${id}-secret-help`}>{type.secretHelp}</span>
					) : null}
				</div>
			) : null}
			{adding && target.scopes.length > 1 ? (
				<div className="grid gap-1.5">
					<span id={`${id}-scope`} className="text-xs text-muted-foreground">
						Portée
					</span>
					<RadioGroup
						aria-labelledby={`${id}-scope`}
						value={draft.scope}
						onValueChange={(value) => patch({ scope: value as ProviderScope })}
						className="sm:grid-cols-2"
					>
						{target.scopes.map((scope) => (
							<RadioGroupItem
								key={scope}
								value={scope}
								className={TILE}
								label={SCOPE_CHOICES[scope].label}
								description={SCOPE_CHOICES[scope].description}
							/>
						))}
					</RadioGroup>
				</div>
			) : adding ? (
				<p className="m-0 text-xs text-muted-foreground">
					{SCOPE_CHOICES[draft.scope].label} :{' '}
					{SCOPE_CHOICES[draft.scope].description.toLowerCase()}
				</p>
			) : null}
			{target.mode === 'edit' && target.askPriority ? (
				<label className={LABEL}>
					Priorité (0 à 100, la plus basse d'abord)
					<input
						inputMode="numeric"
						value={draft.priority}
						onChange={(event) => patch({ priority: event.target.value })}
						className={CONTROL}
					/>
				</label>
			) : null}
			<DialogFooter>
				<Button type="button" variant="outline" onClick={onClose}>
					Annuler
				</Button>
				<Button type="submit" disabled={pending}>
					{pending ? 'Enregistrement…' : 'Enregistrer'}
				</Button>
			</DialogFooter>
		</form>
	)
}
