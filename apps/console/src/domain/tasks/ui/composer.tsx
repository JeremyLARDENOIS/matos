import { ArrowUp, X } from 'lucide-react'
import type {
	FormHTMLAttributes,
	KeyboardEvent,
	KeyboardEventHandler,
	ReactNode,
} from 'react'
import { cn } from '#/lib/utils'

type FormGestures = Pick<
	FormHTMLAttributes<HTMLFormElement>,
	'onDragOver' | 'onDragEnter' | 'onDragLeave' | 'onDrop' | 'onPaste'
>

interface Props extends FormGestures {
	/** Le nom accessible du champ, lu par les lecteurs d'écran. */
	label: string
	placeholder: string
	value: string
	onValueChange: (value: string) => void
	onSubmit: () => void
	/** Remplace le comportement par défaut : Entrée envoie, Maj + Entrée passe à la ligne. */
	onKeyDown?: KeyboardEventHandler<HTMLTextAreaElement>
	submitLabel: string
	submitDisabled?: boolean
	submitTitle?: string
	submitShortcuts?: string
	formLabel?: string
	autoFocus?: boolean
	rows?: number
	/** Les pastilles au-dessus du champ : fichiers, projet, dépôts. */
	chips?: ReactNode
	/** Le bouton « + ». */
	attach: ReactNode
	/** Le sélecteur d'agent. */
	agent?: ReactNode
	model?: string | null
	/** Les boutons placés avant « Envoyer » (arrêter, arrêter et envoyer). */
	actions?: ReactNode
	/** Sous le pied : erreur de création, avertissement. */
	footer?: ReactNode
	className?: string
}

function submitOnEnter(
	event: KeyboardEvent<HTMLTextAreaElement>,
	submit: () => void,
) {
	if (event.key !== 'Enter' || event.nativeEvent.isComposing) return
	if (event.shiftKey) return
	event.preventDefault()
	submit()
}

/** La zone de saisie unique des tâches : « Que veux-tu confier à {agent} ? ». */
export function Composer({
	label,
	placeholder,
	value,
	onValueChange,
	onSubmit,
	onKeyDown,
	submitLabel,
	submitDisabled = false,
	submitTitle,
	submitShortcuts,
	formLabel,
	autoFocus = false,
	rows = 2,
	chips,
	attach,
	agent,
	model,
	actions,
	footer,
	className,
	...gestures
}: Props) {
	return (
		<form
			aria-label={formLabel}
			onSubmit={(event) => {
				event.preventDefault()
				onSubmit()
			}}
			{...gestures}
			className={cn(
				'squircle rounded-xl border bg-card w-full min-w-0 pt-3.5 pr-3 pb-3 pl-3.5 transition sm:pr-3.5 sm:pl-4-colors focus-within:border-input',
				className,
			)}
		>
			{chips}
			<label className="block">
				<span className="sr-only">{label}</span>
				<textarea
					// biome-ignore lint/a11y/noAutofocus: écrire est la seule action de la page qui l'affiche
					autoFocus={autoFocus}
					placeholder={placeholder}
					value={value}
					rows={rows}
					onChange={(event) => onValueChange(event.target.value)}
					onKeyDown={onKeyDown ?? ((event) => submitOnEnter(event, onSubmit))}
					className="block max-h-60 min-h-12 w-full resize-none border-0 bg-transparent p-0 text-base leading-normal text-foreground outline-none field-sizing-content placeholder:text-muted-foreground"
				/>
			</label>
			<div className="mt-2.5 flex flex-wrap items-center gap-1.5">
				{attach}
				{agent}
				{model ? (
					<span className="min-w-0 truncate font-mono text-xs text-muted-foreground">
						{model}
					</span>
				) : null}
				<span className="ml-auto flex flex-wrap items-center justify-end gap-2">
					{actions}
					<button
						type="submit"
						aria-label={submitLabel}
						title={submitTitle}
						aria-keyshortcuts={submitShortcuts}
						disabled={submitDisabled}
						className="squircle grid size-[34px] cursor-pointer place-items-center rounded-md bg-action text-action-foreground transition-colors hover:bg-action/85 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring disabled:cursor-not-allowed disabled:opacity-40"
					>
						<ArrowUp aria-hidden="true" className="size-4" strokeWidth={2.2} />
					</button>
				</span>
			</div>
			{footer}
		</form>
	)
}

/** Les pastilles du Composer, au-dessus du champ. */
export function ComposerChips({ children }: { children: ReactNode }) {
	return <div className="mb-2.5 flex flex-wrap gap-1.5">{children}</div>
}

/** Une pastille retirable : un fichier, le projet, un dépôt. */
export function ComposerChip({
	label,
	icon,
	mono = false,
	onRemove,
}: {
	label: string
	icon?: ReactNode
	mono?: boolean
	onRemove?: () => void
}) {
	return (
		<span
			className={cn(
				'inline-flex min-h-7 max-w-full items-center gap-1.5 rounded-lg bg-tile pl-2.5 text-[12.5px] text-foreground [&>svg]:size-[13px] [&>svg]:shrink-0 [&>svg]:text-muted-foreground',
				onRemove ? 'pr-1' : 'pr-2.5',
			)}
		>
			{icon}
			<span className={cn('truncate', mono && 'font-mono')}>{label}</span>
			{onRemove ? (
				<button
					type="button"
					aria-label={`Retirer ${label}`}
					onClick={onRemove}
					className="grid size-[22px] shrink-0 cursor-pointer place-items-center rounded-md text-muted-foreground hover:bg-foreground/10 hover:text-foreground focus-visible:outline-2 focus-visible:outline-ring"
				>
					<X aria-hidden="true" className="size-3" />
				</button>
			) : null}
		</span>
	)
}
