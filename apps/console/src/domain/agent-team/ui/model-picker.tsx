import { Check, ChevronDown, Search } from 'lucide-react'
import {
	Popover as PopoverPrimitive,
	RadioGroup as RadioGroupPrimitive,
} from 'radix-ui'
import {
	type KeyboardEvent,
	type RefObject,
	useId,
	useRef,
	useState,
} from 'react'
import { matchesQuery } from '#/components/ui/combobox-model'
import { EFFORT_AUTO, EFFORTS } from '#/domain/agent-team/constants'
import {
	badgesOf,
	choiceValue,
	type ModelChoice,
	type ModelChoiceGroup,
	type ModelSource,
	modelLabel,
} from '#/domain/agent-team/model-choice'
import { providerType } from '#/domain/providers/model'
import { INPUT_NAMES, type InputsOf } from '#/domain/providers/model-inputs'
import { InputTag } from '#/domain/providers/ui/input-tag'
import { ProviderLogo } from '#/domain/providers/ui/provider-logo'
import { cn } from '#/lib/utils'

interface Effort {
	value: string
	disabled?: boolean
	onChange: (effort: string) => void
}

interface Props {
	label: string
	id?: string
	groups: ReadonlyArray<ModelChoiceGroup>
	value: ModelChoice
	/** D'où vient le modèle choisi quand aucun groupe ne le porte. */
	source?: ModelSource
	placeholder: string
	disabled?: boolean
	effort?: Effort
	/** Ce que chaque modèle lit en plus du texte. */
	inputsOf?: InputsOf
	onChange: (choice: ModelChoice) => void
	clear?: { label: string; onClear: () => void }
}

const FOCUS =
	'focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-ring'

export function ModelPicker({
	label,
	id,
	groups,
	value,
	source,
	placeholder,
	disabled = false,
	effort,
	inputsOf,
	onChange,
	clear,
}: Props) {
	const [open, setOpen] = useState(false)
	const searchRef = useRef<HTMLInputElement>(null)
	const current =
		groups.find((group) => group.providerKey === value.providerKey) ?? source
	const summary = [
		value.model ? modelLabel(value.model) : placeholder,
		current?.name,
		effort && effort.value !== EFFORT_AUTO ? effort.value : undefined,
	].filter((part) => part !== undefined)

	return (
		<PopoverPrimitive.Root open={open} onOpenChange={setOpen}>
			<PopoverPrimitive.Trigger asChild>
				<button
					type="button"
					id={id}
					disabled={disabled}
					aria-label={`${label} : ${summary.join(', ')}`}
					className="@container flex min-h-[30px] w-full max-w-[460px] min-w-0 items-center gap-2 rounded-md border border-border bg-card px-2.5 text-left text-[13px] text-foreground hover:bg-secondary focus-visible:outline-2 focus-visible:outline-ring disabled:cursor-not-allowed disabled:opacity-50"
				>
					{current ? <ProviderLogo type={current.type} /> : null}
					<span
						className={cn('truncate', !value.model && 'text-muted-foreground')}
					>
						{summary[0]}
					</span>
					<span className="hidden min-w-0 shrink-[99] truncate text-muted-foreground @min-[200px]:block">
						{summary.slice(1).join(' · ')}
					</span>
					<ChevronDown
						aria-hidden="true"
						className="ml-auto size-4 shrink-0 text-muted-foreground"
					/>
				</button>
			</PopoverPrimitive.Trigger>
			<PopoverPrimitive.Portal>
				<PopoverPrimitive.Content
					align="start"
					sideOffset={6}
					collisionPadding={8}
					aria-label={label}
					onOpenAutoFocus={(event) => {
						event.preventDefault()
						searchRef.current?.focus()
					}}
					className={cn(
						'z-50 flex max-w-[calc(100vw-16px)] flex-col overflow-hidden rounded-lg border bg-popover text-[13px] text-popover-foreground shadow-float outline-none sm:flex-row',
						effort ? 'w-[470px]' : 'w-[340px]',
					)}
				>
					<ModelColumns
						searchRef={searchRef}
						label={label}
						groups={groups}
						value={value}
						inputsOf={inputsOf}
						onChange={(choice) => {
							onChange(choice)
							if (!effort) setOpen(false)
						}}
						clear={
							clear && value.model
								? {
										label: clear.label,
										onClear: () => {
											clear.onClear()
											setOpen(false)
										},
									}
								: undefined
						}
					/>
					{effort ? <EffortColumn {...effort} /> : null}
				</PopoverPrimitive.Content>
			</PopoverPrimitive.Portal>
		</PopoverPrimitive.Root>
	)
}

interface ModelColumnsProps {
	searchRef: RefObject<HTMLInputElement | null>
	label: string
	groups: ReadonlyArray<ModelChoiceGroup>
	value: ModelChoice
	inputsOf: Props['inputsOf']
	onChange: (choice: ModelChoice) => void
	clear: Props['clear']
}

function matchingSections(
	groups: ReadonlyArray<ModelChoiceGroup>,
	query: string,
	byProvider: boolean,
) {
	return groups
		.map((group) => ({
			group,
			models: group.models.filter((model) =>
				matchesQuery(
					{
						value: model,
						label: modelLabel(model),
						keywords: byProvider ? `${model} ${group.label}` : model,
					},
					query,
				),
			),
		}))
		.filter(({ models }) => models.length > 0)
}

function ModelColumns({
	searchRef,
	label,
	groups,
	value,
	inputsOf,
	onChange,
	clear,
}: ModelColumnsProps) {
	const uid = useId()
	const [shown, setShown] = useState(
		() =>
			(
				groups.find((group) => group.providerKey === value.providerKey) ??
				groups.find((group) => group.models.includes(value.model)) ??
				groups[0]
			)?.providerKey,
	)
	const [query, setQuery] = useState('')
	const [active, setActive] = useState(0)

	const badges = badgesOf(groups.map((group) => group.name))
	const searching = query.trim() !== ''
	const modelMatches = matchingSections(groups, query, false)
	const sections = searching
		? modelMatches.length > 0
			? modelMatches
			: matchingSections(groups, query, true)
		: groups
				.filter((group) => group.providerKey === shown)
				.map((group) => ({ group, models: group.models }))
	const flat = sections.flatMap(({ group, models }) =>
		models.map((model) => ({ model, providerKey: group.providerKey })),
	)
	const selected = choiceValue(value)

	const onKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
		if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
			event.preventDefault()
			if (flat.length === 0) return
			const step = event.key === 'ArrowDown' ? 1 : -1
			const next = (active + step + flat.length) % flat.length
			setActive(next)
			document
				.getElementById(`${uid}-${next}`)
				?.scrollIntoView?.({ block: 'nearest' })
		}
		if (event.key === 'Enter') {
			event.preventDefault()
			const choice = flat[active]
			if (choice) onChange(choice)
		}
	}

	return (
		<>
			<fieldset
				aria-label="Fournisseurs"
				hidden={groups.length === 0}
				className="m-0 flex min-w-0 shrink-0 gap-1 overflow-auto border-0 border-b bg-rail p-1 sm:max-h-[272px] sm:flex-col sm:border-r sm:border-b-0"
			>
				{groups.map(({ providerKey, label: tooltip, type }, index) => {
					const pressed = !searching && providerKey === shown
					return (
						<button
							key={providerKey}
							type="button"
							aria-pressed={pressed}
							aria-label={tooltip}
							title={tooltip}
							onClick={() => {
								setShown(providerKey)
								setQuery('')
								setActive(0)
							}}
							className={cn(
								'relative grid size-8 shrink-0 place-items-center rounded-md text-muted-foreground hover:bg-secondary',
								FOCUS,
								pressed &&
									'bg-secondary text-foreground after:absolute after:inset-x-2 after:bottom-0 after:h-0.5 after:rounded-full after:bg-primary sm:after:inset-x-auto sm:after:inset-y-2 sm:after:right-0 sm:after:h-auto sm:after:w-0.5',
							)}
						>
							<ProviderLogo type={type} className="size-3.5" />
							<span
								aria-hidden="true"
								className="absolute right-0 bottom-0 rounded-[4px] bg-popover px-0.5 text-[9px] leading-[11px] font-semibold text-foreground"
							>
								{badges[index]}
							</span>
						</button>
					)
				})}
			</fieldset>
			<div className="flex min-w-0 flex-1 flex-col">
				<div className="flex items-center gap-2 border-b px-2.5">
					<Search
						aria-hidden="true"
						className="size-3.5 shrink-0 text-muted-foreground"
					/>
					<input
						ref={searchRef}
						role="combobox"
						aria-label="Rechercher un modèle"
						aria-expanded="true"
						aria-autocomplete="list"
						aria-controls={`${uid}-list`}
						aria-activedescendant={
							flat[active] ? `${uid}-${active}` : undefined
						}
						autoComplete="off"
						spellCheck={false}
						value={query}
						placeholder="Rechercher un modèle…"
						onChange={(event) => {
							setQuery(event.target.value)
							setActive(0)
						}}
						onKeyDown={onKeyDown}
						className="h-8 min-w-0 flex-1 bg-transparent outline-none placeholder:text-muted-foreground"
					/>
				</div>
				<div
					id={`${uid}-list`}
					role="listbox"
					aria-label={`${label} : options`}
					className="max-h-[240px] flex-1 overflow-y-auto overscroll-contain p-1"
				>
					{sections.map(({ group, models }) => (
						<fieldset
							key={group.providerKey}
							aria-label={group.label}
							className="m-0 min-w-0 border-0 p-0"
						>
							<p
								aria-hidden="true"
								className="m-0 truncate px-2 py-1 text-[11.5px] text-muted-foreground"
							>
								<span className="font-medium text-foreground">
									{group.name}
								</span>
								{group.detail ? ` · ${group.detail}` : null}
							</p>
							{group.problem ? (
								<p className="m-0 px-2 py-1 text-signal-attention-ink">
									{group.problem}
								</p>
							) : null}
							{models.map((model) => {
								const choice = { model, providerKey: group.providerKey }
								const key = choiceValue(choice)
								const index = flat.findIndex(
									(candidate) => choiceValue(candidate) === key,
								)
								const inputs =
									inputsOf?.(providerType(group.type).kind, model) ?? []
								const reads = inputs
									.map((input) => INPUT_NAMES[input])
									.join(', ')
								return (
									<button
										type="button"
										key={key}
										id={`${uid}-${index}`}
										role="option"
										tabIndex={-1}
										aria-selected={key === selected}
										aria-label={
											reads
												? `${modelLabel(model)}, lit aussi : ${reads}`
												: undefined
										}
										data-value={key}
										title={model}
										onMouseMove={() => setActive(index)}
										onMouseDown={(event) => event.preventDefault()}
										onClick={() => onChange(choice)}
										className={cn(
											'flex h-7 w-full items-center gap-1.5 rounded-md px-2 text-left',
											index === active && 'bg-foreground/10',
										)}
									>
										<ProviderLogo type={group.type} className="size-3.5" />
										<span className="min-w-0 flex-1 truncate">
											{modelLabel(model)}
										</span>
										{inputs.map((input) => (
											<InputTag key={input} input={input} />
										))}
										{key === selected ? (
											<Check aria-hidden="true" className="size-3.5 shrink-0" />
										) : null}
									</button>
								)
							})}
						</fieldset>
					))}
					{sections.length === 0 ? (
						<p className="m-0 px-2 py-3 text-muted-foreground">
							{groups.length > 0
								? 'Aucun modèle ne correspond'
								: 'Aucun fournisseur ne propose de modèle ici'}
						</p>
					) : null}
				</div>
				{clear ? (
					<button
						type="button"
						onClick={clear.onClear}
						className={cn(
							'border-t px-3 py-1.5 text-left text-muted-foreground hover:bg-secondary hover:text-foreground',
							FOCUS,
						)}
					>
						{clear.label}
					</button>
				) : null}
			</div>
		</>
	)
}

function EffortColumn({ value, disabled = false, onChange }: Effort) {
	const id = useId()
	const efforts = EFFORTS.includes(value) ? EFFORTS : [...EFFORTS, value]
	return (
		<div className="shrink-0 border-t sm:w-[108px] sm:border-t-0 sm:border-l">
			<p
				id={id}
				className="m-0 flex h-[33px] items-center border-b px-3 text-muted-foreground"
			>
				Réflexion
			</p>
			<RadioGroupPrimitive.Root
				aria-labelledby={id}
				value={value}
				onValueChange={onChange}
				disabled={disabled}
				className="grid p-1"
			>
				{efforts.map((effort) => (
					<RadioGroupPrimitive.Item
						key={effort}
						value={effort}
						className={cn(
							'flex h-7 items-center justify-between rounded-md px-2 text-left hover:bg-secondary disabled:cursor-not-allowed disabled:opacity-50 disabled:hover:bg-transparent',
							FOCUS,
						)}
					>
						{effort}
						<RadioGroupPrimitive.Indicator>
							<Check aria-hidden="true" className="size-3.5" />
						</RadioGroupPrimitive.Indicator>
					</RadioGroupPrimitive.Item>
				))}
			</RadioGroupPrimitive.Root>
		</div>
	)
}
