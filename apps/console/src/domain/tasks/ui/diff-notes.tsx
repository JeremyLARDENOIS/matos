import { Check, MessageSquareText, Pencil, Send, Trash2 } from 'lucide-react'
import { type FormEvent, useState } from 'react'
import type { Schemas } from '#/api/api.client'
import { InlineAlert } from '#/components/layout/inline-alert'
import { Button } from '#/components/ui/button'
import { Textarea } from '#/components/ui/textarea'
import { anchorLabel, sendLabel } from '#/domain/tasks/diff-notes'
import {
	useDeleteDiffNote,
	useDiffNotes,
	usePatchDiffNote,
	useSendDiffNotes,
} from '#/domain/tasks/hooks/use-diff-notes'
import { cn } from '#/lib/utils'

export const NOTE_MAX_CHARS = 4000

type Note = Schemas.DiffNoteResponse

export function NoteForm({
	label,
	initial = '',
	submitLabel,
	pending,
	onSubmit,
	onCancel,
}: {
	label: string
	initial?: string
	submitLabel: string
	pending: boolean
	onSubmit: (body: string) => void
	onCancel: () => void
}) {
	const [body, setBody] = useState(initial)
	const submit = (event: FormEvent) => {
		event.preventDefault()
		if (body.trim() !== '') onSubmit(body.trim())
	}
	return (
		<form onSubmit={submit} className="grid gap-2 font-sans">
			<Textarea
				aria-label={label}
				autoFocus
				maxRows={8}
				rows={2}
				maxLength={NOTE_MAX_CHARS}
				value={body}
				onChange={(event) => setBody(event.target.value)}
				placeholder="Ce que l'agent doit changer ici"
			/>
			<div className="flex gap-2">
				<Button
					type="submit"
					size="sm"
					disabled={pending || body.trim() === ''}
				>
					{submitLabel}
				</Button>
				<Button type="button" size="sm" variant="ghost" onClick={onCancel}>
					Annuler
				</Button>
			</div>
		</form>
	)
}

/** Une note affichée sous la dernière ligne qu'elle vise. */
export function InlineNote({
	note,
	onResolve,
	resolving,
}: {
	note: Note
	onResolve: () => void
	resolving: boolean
}) {
	return (
		<div className="squircle my-1 grid gap-1 rounded-md border bg-card px-3 py-2 font-sans text-[13px] whitespace-normal text-foreground">
			<div className="flex items-center gap-2 text-xs text-muted-foreground">
				<MessageSquareText aria-hidden="true" className="size-3.5" />
				<span>
					{note.status === 'draft' ? 'Brouillon' : 'Envoyée à l’agent'}
				</span>
				{note.status === 'sent' ? (
					<Button
						type="button"
						size="sm"
						variant="ghost"
						className="ml-auto"
						onClick={onResolve}
						disabled={resolving}
					>
						<Check aria-hidden="true" />
						Résolue
					</Button>
				) : null}
			</div>
			<p className="m-0 whitespace-pre-wrap">{note.body}</p>
		</div>
	)
}

/** Les brouillons de la personne sur la carte, à envoyer en un seul message. */
export function DiffNoteDrafts({
	cardId,
	onSent,
	className,
}: {
	cardId: string
	onSent?: (agentRun: Schemas.AgentRunOutcome | null | undefined) => void
	className?: string
}) {
	const notes = useDiffNotes(cardId)
	const patch = usePatchDiffNote(cardId)
	const remove = useDeleteDiffNote(cardId)
	const send = useSendDiffNotes(cardId)
	const [editing, setEditing] = useState<string | null>(null)
	const drafts = (notes.data?.items ?? []).filter(
		(note) => note.status === 'draft',
	)
	if (drafts.length === 0) return null
	const sendAll = () =>
		send.mutate(
			{ path: { card_id: cardId } },
			{ onSuccess: (sent) => onSent?.(sent.agent_run) },
		)
	return (
		<section
			aria-label="Notes sur le diff"
			className={cn(
				'squircle grid gap-2 rounded-xl border bg-card px-3.5 py-3 text-[13px]',
				className,
			)}
		>
			<h3 className="m-0 text-[13px] font-semibold">Notes en brouillon</h3>
			<ul className="m-0 grid list-none gap-2 p-0">
				{drafts.map((note) => (
					<li key={note.id} className="grid gap-1">
						<span className="font-mono text-xs text-muted-foreground">
							{anchorLabel(note)}
						</span>
						{editing === note.id ? (
							<NoteForm
								label={`Modifier la note sur ${anchorLabel(note)}`}
								initial={note.body}
								submitLabel="Enregistrer"
								pending={patch.isPending}
								onCancel={() => setEditing(null)}
								onSubmit={(body) =>
									patch.mutate(
										{
											path: { card_id: cardId, note_id: note.id },
											body: { body },
										},
										{ onSuccess: () => setEditing(null) },
									)
								}
							/>
						) : (
							<div className="flex items-start gap-2">
								<p className="m-0 flex-1 whitespace-pre-wrap">{note.body}</p>
								<Button
									type="button"
									size="icon-sm"
									variant="ghost"
									aria-label={`Modifier la note sur ${anchorLabel(note)}`}
									onClick={() => setEditing(note.id)}
								>
									<Pencil aria-hidden="true" />
								</Button>
								<Button
									type="button"
									size="icon-sm"
									variant="ghost"
									aria-label={`Supprimer la note sur ${anchorLabel(note)}`}
									disabled={remove.isPending}
									onClick={() =>
										remove.mutate({
											path: { card_id: cardId, note_id: note.id },
										})
									}
								>
									<Trash2 aria-hidden="true" />
								</Button>
							</div>
						)}
					</li>
				))}
			</ul>
			<div>
				<Button type="button" onClick={sendAll} disabled={send.isPending}>
					<Send aria-hidden="true" />
					{sendLabel(drafts.length)}
				</Button>
			</div>
			{send.isError ? (
				<InlineAlert tone="danger">L'envoi des notes a échoué.</InlineAlert>
			) : null}
		</section>
	)
}
