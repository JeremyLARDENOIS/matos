import { X } from 'lucide-react'
import { type FormEvent, type KeyboardEvent, useState } from 'react'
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
import {
	addAlias,
	type ClientDraft,
	EMPTY_DRAFT,
	validateDraft,
} from '#/domain/clients/model'

interface Props {
	open: boolean
	mode: 'create' | 'edit'
	initial: ClientDraft | null
	pending: boolean
	error: string | null
	onSubmit: (draft: ClientDraft) => void
	onClose: () => void
}

const CONTROL =
	'rounded-sm border bg-background px-[9px] py-1.5 text-[13px] text-foreground outline-none focus-visible:border-primary'
const LABEL = 'grid gap-1 text-xs text-muted-foreground'

export function ClientDialog({
	open,
	mode,
	initial,
	pending,
	error,
	onSubmit,
	onClose,
}: Props) {
	return (
		<Dialog open={open} onOpenChange={(next) => (next ? null : onClose())}>
			<DialogContent aria-describedby={undefined}>
				{open ? (
					<ClientForm
						key={initial?.name ?? 'new'}
						mode={mode}
						initial={initial ?? EMPTY_DRAFT}
						pending={pending}
						error={error}
						onSubmit={onSubmit}
						onClose={onClose}
					/>
				) : null}
			</DialogContent>
		</Dialog>
	)
}

function ClientForm({
	mode,
	initial,
	pending,
	error,
	onSubmit,
	onClose,
}: Omit<Props, 'open' | 'initial'> & { initial: ClientDraft }) {
	const [draft, setDraft] = useState(initial)
	const [aliasInput, setAliasInput] = useState('')
	const [invalid, setInvalid] = useState<string | null>(null)
	const set = (patch: Partial<ClientDraft>) =>
		setDraft((current) => ({ ...current, ...patch }))
	const title = mode === 'create' ? 'Nouveau client' : 'Modifier le client'

	const commitAlias = (): ClientDraft => {
		const next = { ...draft, aliases: addAlias(draft.aliases, aliasInput) }
		setDraft(next)
		setAliasInput('')
		return next
	}

	const onAliasKey = (event: KeyboardEvent<HTMLInputElement>) => {
		if (event.key !== 'Enter' && event.key !== ',') return
		event.preventDefault()
		commitAlias()
	}

	const submit = (event: FormEvent) => {
		event.preventDefault()
		const next = commitAlias()
		const problem = validateDraft(next)
		setInvalid(problem)
		if (!problem) onSubmit(next)
	}

	return (
		<form onSubmit={submit} aria-label={title} className="grid gap-3">
			<DialogHeader>
				<DialogTitle>{title}</DialogTitle>
				<DialogDescription>
					Un client regroupe des projets et les noms sous lesquels on le
					désigne.
				</DialogDescription>
			</DialogHeader>
			{invalid || error ? (
				<InlineAlert tone="danger">{invalid ?? error}</InlineAlert>
			) : null}
			<label htmlFor="client-name" className={LABEL}>
				Nom
				<input
					id="client-name"
					value={draft.name}
					onChange={(event) => set({ name: event.target.value })}
					className={CONTROL}
				/>
			</label>
			<div className="grid gap-1">
				<label htmlFor="client-alias" className={LABEL}>
					Alias
					<input
						id="client-alias"
						value={aliasInput}
						placeholder="Entrée pour ajouter"
						onChange={(event) => setAliasInput(event.target.value)}
						onKeyDown={onAliasKey}
						onBlur={() => {
							if (aliasInput.trim()) commitAlias()
						}}
						className={CONTROL}
					/>
				</label>
				{draft.aliases.length > 0 ? (
					<ul className="m-0 flex list-none flex-wrap gap-1 p-0">
						{draft.aliases.map((alias) => (
							<li
								key={alias}
								className="inline-flex items-center gap-1 rounded-sm bg-secondary px-1.5 text-xs"
							>
								{alias}
								<button
									type="button"
									aria-label={`Retirer l'alias ${alias}`}
									onClick={() =>
										set({
											aliases: draft.aliases.filter((entry) => entry !== alias),
										})
									}
									className="inline-flex cursor-pointer border-0 bg-transparent p-0 text-muted-foreground"
								>
									<X aria-hidden="true" className="size-3" />
								</button>
							</li>
						))}
					</ul>
				) : null}
			</div>
			<label htmlFor="client-notes" className={LABEL}>
				Notes
				<textarea
					id="client-notes"
					rows={4}
					value={draft.notes}
					onChange={(event) => set({ notes: event.target.value })}
					className={CONTROL}
				/>
			</label>
			<DialogFooter>
				<Button type="button" variant="outline" onClick={onClose}>
					Annuler
				</Button>
				<Button type="submit" disabled={pending}>
					{mode === 'create' ? 'Créer le client' : 'Enregistrer'}
				</Button>
			</DialogFooter>
		</form>
	)
}
