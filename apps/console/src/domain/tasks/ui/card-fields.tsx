import { Plus, X } from 'lucide-react'
import { type KeyboardEvent, useRef, useState } from 'react'
import type { Schemas } from '#/api/api.client'
import { Markdown } from '#/components/markdown'
import { Button } from '#/components/ui/button'
import { Checkbox } from '#/components/ui/checkbox'
import { TextInput } from '#/components/ui/text-input'
import { Textarea } from '#/components/ui/textarea'

export type CardPatch = Omit<Schemas.PatchCardRequest, 'expected_version'>

export const MAX_DESCRIPTION = 10_000
export const MAX_CRITERIA = 20
export const MAX_CRITERION = 300
export const MAX_LABELS = 10
export const MAX_LABEL = 30

const SECTION_TITLE = 'm-0 text-[13px] font-semibold text-muted-foreground'
const EDIT_TEXT =
	'min-w-0 flex-1 cursor-text rounded-md px-1 text-left [overflow-wrap:anywhere] hover:bg-secondary/60 focus-visible:outline-2 focus-visible:outline-ring'

export function DescriptionField({
	value,
	onSave,
}: {
	value: string
	onSave: (patch: CardPatch) => void
}) {
	const [draft, setDraft] = useState<string | null>(null)
	const settled = useRef(false)

	const start = () => {
		settled.current = false
		setDraft(value)
	}

	const commit = () => {
		if (settled.current || draft === null) return
		settled.current = true
		setDraft(null)
		if (draft.length <= MAX_DESCRIPTION && draft !== value) {
			onSave({ description: draft })
		}
	}

	const cancel = () => {
		settled.current = true
		setDraft(null)
	}

	const onKeyDown = (event: KeyboardEvent<HTMLTextAreaElement>) => {
		if (event.key === 'Escape') {
			event.preventDefault()
			cancel()
		} else if (event.key === 'Enter' && (event.ctrlKey || event.metaKey)) {
			event.preventDefault()
			commit()
		}
	}

	return (
		<div className="mb-5">
			<h2 className={SECTION_TITLE}>Description</h2>
			{draft === null ? (
				<div className="relative mt-2 rounded-md px-1 py-1 hover:bg-secondary/60">
					<button
						type="button"
						aria-label="Modifier la description"
						onClick={start}
						className="absolute inset-0 cursor-text rounded-md focus-visible:outline-2 focus-visible:outline-ring"
					/>
					{value ? (
						<Markdown
							source={value}
							className="pointer-events-none relative [overflow-wrap:anywhere] [&_a]:pointer-events-auto [&_pre]:pointer-events-auto"
						/>
					) : (
						<span className="pointer-events-none relative text-muted-foreground">
							Ajoute une description
						</span>
					)}
				</div>
			) : (
				<Textarea
					autoFocus
					aria-label="Description"
					value={draft}
					maxLength={MAX_DESCRIPTION}
					showCount
					autoGrow
					maxRows={12}
					onChange={(event) => setDraft(event.target.value)}
					onBlur={commit}
					onKeyDown={onKeyDown}
					className="mt-2"
				/>
			)}
		</div>
	)
}

function criterionKey(
	criteria: ReadonlyArray<Schemas.CriterionDto>,
	index: number,
): string {
	const text = criteria[index]?.text ?? ''
	const nth = criteria.slice(0, index).filter((c) => c.text === text).length
	return `${text}#${nth}`
}

function CriterionRow({
	criterion,
	onToggle,
	onEdit,
	onRemove,
}: {
	criterion: Schemas.CriterionDto
	onToggle: (done: boolean) => void
	onEdit: (text: string) => void
	onRemove: () => void
}) {
	const [draft, setDraft] = useState<string | null>(null)
	const settled = useRef(false)

	const commit = () => {
		if (settled.current || draft === null) return
		settled.current = true
		const next = draft.trim()
		setDraft(null)
		if (next && next !== criterion.text) onEdit(next)
	}

	return (
		<li className="flex items-start gap-2">
			<span className="mt-0.5 flex">
				<Checkbox
					aria-label={`Critère : ${criterion.text}`}
					checked={criterion.done}
					onCheckedChange={(checked) => onToggle(checked === true)}
				/>
			</span>
			{draft === null ? (
				<button
					type="button"
					aria-label={`Modifier le critère : ${criterion.text}`}
					onClick={() => {
						settled.current = false
						setDraft(criterion.text)
					}}
					className={`${EDIT_TEXT} ${criterion.done ? 'text-muted-foreground line-through' : ''}`}
				>
					{criterion.text}
				</button>
			) : (
				<TextInput
					autoFocus
					aria-label="Texte du critère"
					value={draft}
					maxLength={MAX_CRITERION}
					onChange={(event) => setDraft(event.target.value)}
					onBlur={commit}
					onKeyDown={(event) => {
						if (event.key === 'Enter') commit()
						if (event.key === 'Escape') {
							settled.current = true
							setDraft(null)
						}
					}}
					wrapperClassName="min-w-0 flex-1"
				/>
			)}
			<Button
				type="button"
				variant="ghost"
				size="icon-sm"
				aria-label={`Retirer le critère : ${criterion.text}`}
				onClick={onRemove}
			>
				<X aria-hidden="true" />
			</Button>
		</li>
	)
}

export function CriteriaField({
	criteria,
	onSave,
}: {
	criteria: ReadonlyArray<Schemas.CriterionDto>
	onSave: (patch: CardPatch) => void
}) {
	const [added, setAdded] = useState('')
	const full = criteria.length >= MAX_CRITERIA
	const save = (next: Schemas.CriterionDto[]) =>
		onSave({ acceptance_criteria: next })

	const add = () => {
		const text = added.trim()
		if (!text || full || text.length > MAX_CRITERION) return
		setAdded('')
		save([...criteria, { text, done: false }])
	}

	return (
		<div className="mb-5">
			<h2 className={SECTION_TITLE}>Critères d'acceptation</h2>
			{criteria.length > 0 ? (
				<ul className="m-0 mt-2 flex list-none flex-col gap-2 p-0">
					{criteria.map((criterion, index) => (
						<CriterionRow
							key={criterionKey(criteria, index)}
							criterion={criterion}
							onToggle={(done) =>
								save(criteria.map((c, i) => (i === index ? { ...c, done } : c)))
							}
							onEdit={(text) =>
								save(criteria.map((c, i) => (i === index ? { ...c, text } : c)))
							}
							onRemove={() => save(criteria.filter((_, i) => i !== index))}
						/>
					))}
				</ul>
			) : null}
			{full ? (
				<p className="m-0 mt-2 text-xs text-muted-foreground">
					{`Tu as atteint la limite de ${MAX_CRITERIA} critères`}
				</p>
			) : (
				<div className="mt-2 flex items-center gap-2">
					<TextInput
						aria-label="Nouveau critère"
						placeholder="Ajouter un critère"
						value={added}
						maxLength={MAX_CRITERION}
						onChange={(event) => setAdded(event.target.value)}
						onKeyDown={(event) => {
							if (event.key === 'Enter') {
								event.preventDefault()
								add()
							}
						}}
						wrapperClassName="min-w-0 flex-1"
					/>
					<Button
						type="button"
						variant="outline"
						size="icon"
						aria-label="Ajouter le critère"
						disabled={!added.trim()}
						onClick={add}
					>
						<Plus aria-hidden="true" />
					</Button>
				</div>
			)}
		</div>
	)
}

export function LabelsField({
	labels,
	onSave,
}: {
	labels: ReadonlyArray<string>
	onSave: (patch: CardPatch) => void
}) {
	const [added, setAdded] = useState('')
	const full = labels.length >= MAX_LABELS

	const add = () => {
		const text = added.trim()
		if (!text || full || text.length > MAX_LABEL) return
		setAdded('')
		if (!labels.includes(text)) onSave({ labels: [...labels, text] })
	}

	return (
		<div className="flex flex-col items-end gap-1.5">
			{labels.length > 0 ? (
				<ul className="m-0 flex list-none flex-wrap justify-end gap-1.5 p-0">
					{labels.map((label) => (
						<li
							key={label}
							className="inline-flex items-center gap-1 rounded-md bg-secondary py-0.5 pr-0.5 pl-2 text-xs"
						>
							{label}
							<Button
								type="button"
								variant="ghost"
								size="icon-sm"
								className="size-5"
								aria-label={`Retirer l'étiquette ${label}`}
								onClick={() =>
									onSave({ labels: labels.filter((l) => l !== label) })
								}
							>
								<X aria-hidden="true" className="size-3" />
							</Button>
						</li>
					))}
				</ul>
			) : null}
			{full ? (
				<span className="text-xs text-muted-foreground">
					{`Limite de ${MAX_LABELS} étiquettes atteinte`}
				</span>
			) : (
				<TextInput
					aria-label="Nouvelle étiquette"
					placeholder="Ajouter une étiquette"
					value={added}
					maxLength={MAX_LABEL}
					onChange={(event) => setAdded(event.target.value)}
					onKeyDown={(event) => {
						if (event.key === 'Enter') {
							event.preventDefault()
							add()
						}
					}}
					wrapperClassName="w-44"
				/>
			)}
		</div>
	)
}
