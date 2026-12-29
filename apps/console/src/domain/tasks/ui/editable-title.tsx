import { Pencil } from 'lucide-react'
import { useState } from 'react'

const HEADING =
	'm-0 min-w-0 flex-1 text-[28px] leading-tight font-semibold tracking-[-0.035em] text-balance'

interface Props {
	title: string
	pending?: boolean
	onSave: (title: string) => void
}

/** Le titre de la tâche : un clic le rend modifiable, Entrée l'enregistre, Échap l'abandonne. */
export function EditableTitle({ title, pending = false, onSave }: Props) {
	const [draft, setDraft] = useState<string | null>(null)

	const commit = () => {
		const next = draft?.trim() ?? ''
		setDraft(null)
		if (next && next !== title) onSave(next)
	}

	if (draft === null) {
		return (
			<h1 className={HEADING}>
				<button
					type="button"
					aria-label="Modifier le titre"
					disabled={pending}
					onClick={() => setDraft(title)}
					className="group/title flex max-w-full cursor-text items-start gap-2 rounded-md text-left hover:bg-secondary/60 focus-visible:outline-2 focus-visible:outline-ring"
				>
					<span>{title}</span>
					<Pencil
						aria-hidden="true"
						className="mt-3 size-3.5 shrink-0 text-muted-foreground opacity-0 group-hover/title:opacity-100 group-focus-visible/title:opacity-100"
					/>
				</button>
			</h1>
		)
	}
	return (
		<h1 className={HEADING}>
			<input
				// biome-ignore lint/a11y/noAutofocus: l'édition vient d'être demandée par un clic
				autoFocus
				aria-label="Titre de la tâche"
				value={draft}
				onChange={(event) => setDraft(event.target.value)}
				onBlur={commit}
				onKeyDown={(event) => {
					if (event.key === 'Enter') event.currentTarget.blur()
					if (event.key === 'Escape') setDraft(null)
				}}
				className="w-full rounded-md border border-primary bg-background px-1.5 text-[28px] leading-tight font-semibold tracking-[-0.035em] outline-none"
			/>
		</h1>
	)
}
