import { Check } from 'lucide-react'
import { Fragment, useState } from 'react'
import { InlineAlert } from '#/components/layout/inline-alert'
import {
	type DiffLine,
	parsePatch,
	stepLabel,
} from '#/domain/tasks/checkpoints'
import {
	extendSelection,
	inSelection,
	type LineSelection,
	type LineTarget,
	notesEndingAt,
	numberPatch,
} from '#/domain/tasks/diff-notes'
import {
	useCreateDiffNote,
	useDiffNotes,
	usePatchDiffNote,
} from '#/domain/tasks/hooks/use-diff-notes'
import {
	useRunCheckpoint,
	useRunCheckpoints,
} from '#/domain/tasks/hooks/use-run-checkpoints'
import { InlineNote, NoteForm } from '#/domain/tasks/ui/diff-notes'
import { cn } from '#/lib/utils'

const LINE_CLASS = {
	add: 'text-signal-success',
	remove: 'text-signal-danger',
	hunk: 'text-muted-foreground',
	meta: 'text-muted-foreground',
	context: '',
} as const

const DIFF =
	'squircle m-0 max-h-96 overflow-auto rounded-lg bg-tile px-3.5 py-3 font-mono text-xs leading-[1.7]'

export function RunCheckpoints({
	runId,
	enabled,
	cardId = null,
}: {
	runId: string
	enabled: boolean
	/** La carte du run : on peut alors annoter les lignes du diff. */
	cardId?: string | null
}) {
	const list = useRunCheckpoints(runId, enabled)
	const [selected, setSelected] = useState<number | null>(null)
	const steps = list.data?.checkpoints ?? []
	if (steps.length === 0) return null
	const current = steps.find((step) => step.seq === selected)
	return (
		<section aria-label="Étapes" className="grid gap-3">
			<ul className="m-0 flex list-none flex-wrap gap-1.5 p-0">
				{steps.map((step) => (
					<li key={step.seq}>
						<button
							type="button"
							aria-pressed={step.seq === selected}
							onClick={() =>
								setSelected(step.seq === selected ? null : step.seq)
							}
							className={cn(
								'inline-flex min-h-7 items-center gap-1.5 rounded-full bg-signal-success-soft px-2.5 text-[12.5px] font-medium text-signal-success outline-none hover:ring-1 hover:ring-signal-success/40 focus-visible:outline-2 focus-visible:outline-ring',
								step.seq === selected && 'ring-1 ring-signal-success',
							)}
						>
							<Check aria-hidden="true" className="size-3.5" />
							{stepLabel(step)}
						</button>
					</li>
				))}
			</ul>
			{current ? (
				<StepDiff runId={runId} step={current} cardId={cardId} />
			) : null}
		</section>
	)
}

function StepDiff({
	runId,
	step,
	cardId,
}: {
	runId: string
	step: { seq: number; truncated: boolean; files: ReadonlyArray<string> }
	cardId: string | null
}) {
	const detail = useRunCheckpoint(runId, step.truncated ? null : step.seq)
	if (step.truncated) {
		return (
			<div className="grid gap-1 text-[13px]">
				<p className="m-0 text-muted-foreground">
					Diff trop volumineux, seules les statistiques sont gardées
				</p>
				<ul className={cn(DIFF, 'list-none')}>
					{step.files.map((file) => (
						<li key={file}>{file}</li>
					))}
				</ul>
			</div>
		)
	}
	if (detail.isError) {
		return (
			<InlineAlert tone="danger">Impossible de charger le diff.</InlineAlert>
		)
	}
	if (!detail.data) {
		return <p className="m-0 text-[13px] text-muted-foreground">Chargement…</p>
	}
	const lines = parsePatch(detail.data.patch)
	return (
		<section aria-label="Modification proposée">
			{cardId ? (
				<AnnotatedDiff
					lines={lines}
					cardId={cardId}
					runId={runId}
					seq={step.seq}
				/>
			) : (
				<pre className={DIFF}>
					{lines.map((line, index) => (
						<div
							// biome-ignore lint/suspicious/noArrayIndexKey: diff lines have no identity
							key={index}
							data-kind={line.kind}
							className={cn('whitespace-pre', LINE_CLASS[line.kind])}
						>
							{line.text || ' '}
						</div>
					))}
				</pre>
			)}
		</section>
	)
}

const SIDE_NAME = { new: 'nouveau', old: 'ancien' } as const

function gutterLabel(target: LineTarget): string {
	return `Ligne ${target.line} de ${target.path} (côté ${SIDE_NAME[target.side]})`
}

function AnnotatedDiff({
	lines,
	cardId,
	runId,
	seq,
}: {
	lines: ReadonlyArray<DiffLine>
	cardId: string
	runId: string
	seq: number
}) {
	const notes = useDiffNotes(cardId).data?.items ?? []
	const create = useCreateDiffNote(cardId)
	const patch = usePatchDiffNote(cardId)
	const [selection, setSelection] = useState<LineSelection | null>(null)
	const numbered = numberPatch(lines)
	const save = (range: LineSelection, body: string) =>
		create.mutate(
			{
				path: { card_id: cardId },
				body: {
					run_id: runId,
					step_id: seq,
					path: range.path,
					start_line: range.start,
					end_line: range.end,
					side: range.side,
					body,
				},
			},
			{ onSuccess: () => setSelection(null) },
		)
	return (
		<div className="grid gap-1.5">
			<p className="m-0 text-xs text-muted-foreground">
				Clique sur un numéro de ligne pour l'annoter, Maj-clic pour étendre.
			</p>
			<div className={DIFF}>
				{numbered.map((line) => {
					const { target } = line
					const selected = target !== null && inSelection(selection, target)
					const ending = target ? notesEndingAt(notes, target) : []
					const formHere =
						selection !== null &&
						target !== null &&
						selected &&
						target.line === selection.end
					return (
						<Fragment key={line.position}>
							<div
								className={cn(
									'flex',
									selected && 'rounded-sm bg-signal-attention-soft',
								)}
							>
								{target ? (
									<button
										type="button"
										aria-label={gutterLabel(target)}
										aria-pressed={selected}
										onClick={(event) =>
											setSelection(
												extendSelection(selection, target, event.shiftKey),
											)
										}
										className="w-9 shrink-0 pr-2 text-right text-muted-foreground outline-none select-none hover:text-foreground focus-visible:outline-2 focus-visible:outline-ring"
									>
										{target.line}
									</button>
								) : (
									<span aria-hidden="true" className="w-9 shrink-0" />
								)}
								<div
									data-kind={line.kind}
									className={cn('flex-1 whitespace-pre', LINE_CLASS[line.kind])}
								>
									{line.text || ' '}
								</div>
							</div>
							{ending.map((note) => (
								<InlineNote
									key={note.id}
									note={note}
									resolving={patch.isPending}
									onResolve={() =>
										patch.mutate({
											path: { card_id: cardId, note_id: note.id },
											body: { status: 'resolved' },
										})
									}
								/>
							))}
							{formHere ? (
								<div className="my-1">
									<NoteForm
										label="Note sur les lignes choisies"
										submitLabel="Ajouter la note"
										pending={create.isPending}
										onCancel={() => setSelection(null)}
										onSubmit={(body) => save(selection, body)}
									/>
								</div>
							) : null}
						</Fragment>
					)
				})}
			</div>
			{create.isError ? (
				<InlineAlert tone="danger">
					La note n'a pas été enregistrée.
				</InlineAlert>
			) : null}
		</div>
	)
}
