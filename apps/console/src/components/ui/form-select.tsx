import {
	Children,
	type ChangeEvent,
	type ComponentProps,
	Fragment,
	isValidElement,
	type ReactElement,
	type ReactNode,
} from 'react'
import {
	Select,
	SelectContent,
	SelectItem,
	SelectTrigger,
	SelectValue,
} from '#/components/ui/select'

/** Radix refuse une valeur vide : « aucun choix » passe par ce marqueur. */
const EMPTY = '__empty__'

interface Choice {
	value: string
	label: ReactNode
	disabled: boolean
}

function textOf(node: ReactNode): string {
	if (typeof node === 'string' || typeof node === 'number') return String(node)
	if (Array.isArray(node)) return node.map(textOf).join('')
	return ''
}

function collect(children: ReactNode, into: Choice[]) {
	for (const child of Children.toArray(children)) {
		if (!isValidElement(child)) continue
		const element = child as ReactElement<
			ComponentProps<'option'> & { children?: ReactNode }
		>
		if (element.type === Fragment) {
			collect(element.props.children, into)
		} else if (typeof element.type === 'function') {
			// Un composant sans état qui produit des `<option>` (comme `Options`).
			collect((element.type as (props: unknown) => ReactNode)(element.props), into)
		} else if (element.type === 'option') {
			const { value, children: label, disabled } = element.props
			into.push({
				value: value === undefined ? textOf(label) : String(value),
				label,
				disabled: Boolean(disabled),
			})
		}
	}
}

type Props = Omit<
	ComponentProps<'select'>,
	'onChange' | 'value' | 'defaultValue' | 'size'
> & {
	value?: string | number
	onChange?: (event: ChangeEvent<HTMLSelectElement>) => void
	/** Montré quand la valeur ne correspond à aucune option. */
	placeholder?: string
}

/**
 * Le `Select` de shadcn avec l'interface d'un `<select>` : les `<option>`
 * enfants deviennent les choix, et `onChange` reçoit un évènement dont
 * `target.value` est la valeur choisie.
 */
export function FormSelect({
	value,
	onChange,
	children,
	className,
	disabled,
	id,
	placeholder,
	name,
	required,
	...rest
}: Props) {
	const choices: Choice[] = []
	collect(children, choices)
	const current = value === undefined ? '' : String(value)
	const known = choices.some((choice) => choice.value === current)
	const encode = (raw: string) => (raw === '' ? EMPTY : raw)
	return (
		<Select
			value={known ? encode(current) : undefined}
			disabled={disabled}
			name={name}
			required={required}
			onValueChange={(next) => {
				const chosen = next === EMPTY ? '' : next
				onChange?.({
					target: { value: chosen, name },
					currentTarget: { value: chosen, name },
				} as ChangeEvent<HTMLSelectElement>)
			}}
		>
			<SelectTrigger
				id={id}
				data-value={current}
				className={className}
				aria-label={rest['aria-label']}
				aria-labelledby={rest['aria-labelledby']}
				aria-describedby={rest['aria-describedby']}
			>
				<SelectValue placeholder={placeholder} />
			</SelectTrigger>
			<SelectContent>
				{choices.map((choice) => (
					<SelectItem
						key={choice.value}
						value={encode(choice.value)}
						data-choice={choice.value}
						disabled={choice.disabled}
					>
						{choice.label}
					</SelectItem>
				))}
			</SelectContent>
		</Select>
	)
}
