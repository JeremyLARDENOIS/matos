import { Check } from 'lucide-react'
import { cn } from '#/lib/utils'

export interface StepperItem<Id extends string> {
	id: Id
	label: string
}

interface Props<Id extends string> {
	items: ReadonlyArray<StepperItem<Id>>
	current: Id
	disabled?: boolean
	onSelect: (id: Id) => void
}

const STEP = 'flex items-center gap-2 text-[13px] whitespace-nowrap'
const DOT =
	'flex size-6 shrink-0 items-center justify-center rounded-full border text-xs font-semibold tabular-nums'

export function WizardStepper<Id extends string>({
	items,
	current,
	disabled = false,
	onSelect,
}: Props<Id>) {
	const reached = items.findIndex((item) => item.id === current)
	return (
		<ol
			aria-label="Étapes de création"
			className="m-0 flex shrink-0 list-none items-center gap-3 border-b border-rail-border px-5 py-3"
		>
			{items.map((item, index) => (
				<li
					key={item.id}
					aria-current={index === reached ? 'step' : undefined}
					className={cn(
						'flex items-center gap-3',
						index > 0 &&
							'flex-1 before:h-px before:min-w-3 before:flex-1 before:bg-border',
						index > 0 && index <= reached && 'before:bg-primary',
					)}
				>
					{index < reached ? (
						<button
							type="button"
							disabled={disabled}
							onClick={() => onSelect(item.id)}
							className={cn(
								STEP,
								'rounded-md text-foreground hover:underline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring',
							)}
						>
							<span
								className={cn(
									DOT,
									'border-primary bg-primary text-primary-foreground',
								)}
							>
								<Check aria-hidden="true" className="size-3.5" />
							</span>
							<span className="max-sm:sr-only">{item.label}</span>
						</button>
					) : (
						<span
							className={cn(
								STEP,
								index === reached
									? 'font-semibold text-foreground'
									: 'text-muted-foreground',
							)}
						>
							<span
								aria-hidden="true"
								className={cn(DOT, index === reached && 'border-primary')}
							>
								{index + 1}
							</span>
							<span className={cn(index > reached && 'max-sm:sr-only')}>
								{item.label}
							</span>
						</span>
					)}
				</li>
			))}
		</ol>
	)
}
