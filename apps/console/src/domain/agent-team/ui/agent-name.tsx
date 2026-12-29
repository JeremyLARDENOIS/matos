import { Pencil } from 'lucide-react'
import { type KeyboardEvent, useEffect, useRef, useState } from 'react'

const NAME_TEXT = 'text-[21px] leading-[1.15] font-semibold tracking-[-0.02em]'
const NAME_MAX = 120

interface Props {
	name: string
	editing: boolean
	disabled: boolean
	onEditingChange: (editing: boolean) => void
	onRename: (name: string) => void
}

function NameInput({
	name,
	onSubmit,
	onCancel,
}: {
	name: string
	onSubmit: (value: string) => void
	onCancel: () => void
}) {
	const [value, setValue] = useState(name)
	const input = useRef<HTMLInputElement>(null)
	const closed = useRef(false)

	useEffect(() => {
		input.current?.focus()
		input.current?.select()
	}, [])

	const close = (action: () => void) => {
		if (closed.current) return
		closed.current = true
		action()
	}
	const submit = () => close(() => onSubmit(value))
	const onKeyDown = (event: KeyboardEvent) => {
		if (event.nativeEvent.isComposing) return
		if (event.key !== 'Enter' && event.key !== 'Escape') return
		event.preventDefault()
		if (event.key === 'Enter') submit()
		else close(onCancel)
	}

	return (
		<input
			ref={input}
			data-escape-cancels=""
			aria-label="Nom de l'agent"
			value={value}
			maxLength={NAME_MAX}
			onChange={(event) => setValue(event.target.value)}
			onKeyDown={onKeyDown}
			onBlur={submit}
			className={`-mx-1.5 -my-0.5 field-sizing-content min-w-40 max-w-full rounded-md border border-primary bg-card px-1.5 py-px outline-0 ${NAME_TEXT}`}
		/>
	)
}

export function AgentName({
	name,
	editing,
	disabled,
	onEditingChange,
	onRename,
}: Props) {
	const button = useRef<HTMLButtonElement>(null)
	const restoreFocus = useRef(false)

	useEffect(() => {
		if (editing || !restoreFocus.current) return
		restoreFocus.current = false
		if (document.activeElement === document.body)
			button.current?.focus({ preventScroll: true })
	}, [editing])

	const finish = () => {
		restoreFocus.current = true
		onEditingChange(false)
	}

	if (editing)
		return (
			<>
				<h1 className="sr-only">{name}</h1>
				<NameInput
					name={name}
					onCancel={finish}
					onSubmit={(value) => {
						const next = value.trim()
						finish()
						if (next && next !== name) onRename(next)
					}}
				/>
			</>
		)
	return (
		<div className="flex min-w-0 items-center gap-1">
			<h1
				title="Double-clique pour renommer"
				onDoubleClick={disabled ? undefined : () => onEditingChange(true)}
				className={`m-0 cursor-text [overflow-wrap:anywhere] ${NAME_TEXT}`}
			>
				{name}
			</h1>
			<button
				ref={button}
				type="button"
				aria-label="Renommer l'agent"
				title="Renommer"
				disabled={disabled}
				onClick={() => onEditingChange(true)}
				className="grid size-6 shrink-0 cursor-pointer place-items-center rounded-sm text-muted-foreground hover:bg-secondary hover:text-foreground focus-visible:outline-2 focus-visible:outline-ring disabled:cursor-default disabled:opacity-50"
			>
				<Pencil aria-hidden="true" className="size-3.5" />
			</button>
		</div>
	)
}
