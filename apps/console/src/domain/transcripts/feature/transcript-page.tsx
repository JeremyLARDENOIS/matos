import { type FormEvent, useState } from 'react'
import { InlineAlert } from '#/components/layout/inline-alert'
import { Page } from '#/components/layout/page'
import { PageHeader } from '#/components/layout/page-header'
import { SectionCard } from '#/components/layout/section-card'
import { Button } from '#/components/ui/button'
import { FormSelect } from '#/components/ui/form-select'
import { useProjects } from '#/domain/projects/hooks/use-projects'
import { useFileDrop } from '#/domain/transcripts/hooks/use-file-drop'
import { useReadDocument } from '#/domain/transcripts/hooks/use-read-document'
import { useTranscribe } from '#/domain/transcripts/hooks/use-transcribe'
import {
	useMoveCard,
	useProposedCards,
	useSubmitTranscript,
	useTranscriptRun,
} from '#/domain/transcripts/hooks/use-transcript-submission'
import {
	bodyOf,
	EMPTY_DRAFT,
	proposedOf,
	submitBody,
	type TranscriptDraft,
	validateDraft,
	withBody,
	withTranscript,
} from '#/domain/transcripts/model'
import { namedSlots } from '#/domain/transcripts/participants'
import {
	importTranscript,
	isAudioFile,
	isPdfFile,
	titleFromFileName,
	validateTranscriptFile,
} from '#/domain/transcripts/transcript-import'
import {
	plainLines,
	turnLines,
	voicesOf,
} from '#/domain/transcripts/transcript-lines'
import { CONTROL, LABEL } from '#/domain/transcripts/ui/form-styles'
import { ParticipantSlots } from '#/domain/transcripts/ui/participant-slots'
import { ProposedCards } from '#/domain/transcripts/ui/proposed-cards'
import { RunStatus } from '#/domain/transcripts/ui/run-status'
import {
	type ImportedFile,
	type Pending,
	TranscriptDropzone,
} from '#/domain/transcripts/ui/transcript-dropzone'
import { isApiRequestError } from '#/lib/api-error'

interface Submitted {
	runId: string
	transcriptId: string
}

function voicesNote(voices: number): string {
	if (voices === 0) return 'voix non séparées'
	return `${voices} voix détectée${voices > 1 ? 's' : ''}`
}

function submitErrorMessage(error: unknown): string {
	const status = isApiRequestError(error) ? error.status : undefined
	if (status === 403) return "Tu n'as pas le droit de déposer un transcript."
	if (status === 422) return 'Le transcript est invalide.'
	return "L'envoi a échoué. Réessaie."
}

function moveErrorMessage(error: unknown): string {
	if (isApiRequestError(error) && error.status === 409) {
		return 'Cette tâche a changé entre-temps : la liste vient d’être mise à jour.'
	}
	return 'Le déplacement a échoué. Réessaie.'
}

export function TranscriptPage() {
	const [draft, setDraft] = useState<TranscriptDraft>(EMPTY_DRAFT)
	const [waiting, setWaiting] = useState<File | null>(null)
	const [imported, setImported] = useState<ImportedFile | null>(null)
	const [fileError, setFileError] = useState<string | null>(null)
	const [invalid, setInvalid] = useState<string | null>(null)
	const [submitted, setSubmitted] = useState<Submitted | null>(null)
	const projects = useProjects(false)
	const transcribe = useTranscribe()
	const readDocument = useReadDocument()
	const submit = useSubmitTranscript()
	const run = useTranscriptRun(submitted?.runId ?? null)
	const succeeded = run.data?.status === 'succeeded'
	const cards = useProposedCards(succeeded)
	const move = useMoveCard()
	const set = (patch: Partial<TranscriptDraft>) =>
		setDraft((current) => ({ ...current, ...patch }))

	const pending: Pending | null = transcribe.fileName
		? { label: 'Transcription en cours…', fileName: transcribe.fileName }
		: readDocument.fileName
			? { label: 'Lecture du PDF en cours…', fileName: readDocument.fileName }
			: null

	const fill = (
		file: File,
		note: string,
		change: (draft: TranscriptDraft) => TranscriptDraft,
	) => {
		setDraft((current) => ({
			...change(current),
			title:
				current.title.trim() === ''
					? titleFromFileName(file.name)
					: current.title,
		}))
		setImported({ name: file.name, note })
		setWaiting(null)
	}

	const handleFile = async (file: File) => {
		setFileError(null)
		const problem = validateTranscriptFile(file)
		if (problem) {
			setFileError(problem)
			return
		}
		if (isAudioFile(file.name) || isPdfFile(file.name)) {
			setWaiting(file)
			setImported(null)
			return
		}
		const lines = importTranscript(file.name, await file.text())
		const slots = namedSlots(lines)
		fill(file, `${slots.length} participant(s) détecté(s)`, (current) =>
			withTranscript(current, lines, slots),
		)
	}

	const start = async (file: File) => {
		setFileError(null)
		setInvalid(null)
		if (isPdfFile(file.name)) {
			const outcome = await readDocument.run(file)
			if (outcome.kind === 'failed') setFileError(outcome.message)
			if (outcome.kind === 'done') {
				fill(file, `lu par ${outcome.model}`, (current) =>
					withTranscript(current, plainLines(outcome.text)),
				)
			}
			return
		}
		const outcome = await transcribe.run(file)
		if (outcome.kind === 'failed') setFileError(outcome.message)
		if (outcome.kind === 'done') {
			const lines =
				outcome.turns.length > 0
					? turnLines(outcome.turns)
					: plainLines(outcome.text)
			fill(
				file,
				`transcrit par ${outcome.model} · ${voicesNote(voicesOf(lines).length)}`,
				(current) => withTranscript(current, lines),
			)
		}
	}

	const body = bodyOf(draft)
	const waitingAction =
		waiting && isPdfFile(waiting.name)
			? 'Lire le PDF'
			: 'Lancer la transcription'

	const drop = useFileDrop(
		(file) => void handleFile(file),
		setFileError,
		pending !== null,
	)

	const cancel = () => {
		transcribe.cancel()
		readDocument.cancel()
	}

	const onSubmit = (event: FormEvent) => {
		event.preventDefault()
		const problem =
			waiting && body.trim() === ''
				? `Clique d’abord sur « ${waitingAction} ».`
				: validateDraft(draft)
		setInvalid(problem ?? null)
		if (problem) return
		submit.mutate(
			{
				body: submitBody(
					draft,
					projects.data?.items.map((item) => item.project) ?? [],
				),
			},
			{
				onSuccess: (response) =>
					setSubmitted({
						runId: response.run_id,
						transcriptId: response.transcript_id,
					}),
			},
		)
	}

	const reset = () => {
		setSubmitted(null)
		setDraft(EMPTY_DRAFT)
		setWaiting(null)
		setImported(null)
		setFileError(null)
		submit.reset()
		move.reset()
	}

	if (submitted) {
		const proposed = proposedOf(cards.data?.items ?? [], submitted.transcriptId)
		return (
			<Page className="leading-[1.4]">
				<PageHeader
					title="Transcript déposé"
					description="Les agents analysent le transcript et proposent des tâches à valider."
					actions={
						<Button variant="outline" onClick={reset}>
							Déposer un autre transcript
						</Button>
					}
				/>
				<SectionCard title="Analyse">
					<RunStatus run={run.data} error={run.isError} />
				</SectionCard>
				{succeeded ? (
					<SectionCard title="Tâches proposées" flush={false}>
						{move.isError ? (
							<InlineAlert tone="danger" className="mb-2.5">
								{moveErrorMessage(move.error)}
							</InlineAlert>
						) : null}
						{cards.isError ? (
							<InlineAlert tone="danger">
								Impossible de charger les tâches proposées.
							</InlineAlert>
						) : cards.isPending ? (
							<output className="text-[13px] text-muted-foreground">
								Chargement…
							</output>
						) : proposed.length === 0 ? (
							<p className="m-0 text-[13px] text-muted-foreground">
								Aucune tâche proposée pour ce transcript.
							</p>
						) : (
							<ProposedCards
								cards={proposed}
								busy={move.isPending}
								onMove={(card, to) =>
									move.mutate({
										path: { card_id: card.id },
										body: { to, expected_version: card.version },
									})
								}
							/>
						)}
					</SectionCard>
				) : null}
			</Page>
		)
	}

	return (
		<Page className="leading-[1.4]">
			<PageHeader
				title="Déposer un transcript"
				description="Dépose un fichier ou colle le texte : les agents en tirent des tâches à valider."
			/>
			<form
				onSubmit={onSubmit}
				aria-label="Nouveau transcript"
				className="grid gap-3"
			>
				{invalid || submit.isError ? (
					<InlineAlert tone="danger">
						{invalid ?? submitErrorMessage(submit.error)}
					</InlineAlert>
				) : null}
				<TranscriptDropzone
					imported={imported}
					error={fileError}
					isDragging={drop.isDragging}
					disabled={submit.isPending}
					pending={pending}
					dropHandlers={drop.handlers}
					onFileSelected={(file) => void handleFile(file)}
					waiting={
						waiting ? { fileName: waiting.name, action: waitingAction } : null
					}
					onStart={() => {
						if (waiting) void start(waiting)
					}}
					onRemove={() => {
						setFileError(null)
						if (waiting) {
							setWaiting(null)
							return
						}
						setImported(null)
						setDraft((current) => withTranscript(current, []))
					}}
					onCancel={cancel}
				/>
				<ParticipantSlots
					slots={draft.participants}
					lines={draft.lines}
					disabled={submit.isPending}
					onChange={(participants) => set({ participants })}
				/>
				<label htmlFor="transcript-body" className={LABEL}>
					Transcript
					<textarea
						id="transcript-body"
						rows={12}
						value={body}
						onChange={(event) => {
							const edited = event.target.value
							setDraft((current) => withBody(current, edited))
						}}
						className={CONTROL}
					/>
				</label>
				<label htmlFor="transcript-title" className={LABEL}>
					Titre
					<input
						id="transcript-title"
						value={draft.title}
						onChange={(event) => set({ title: event.target.value })}
						className={CONTROL}
					/>
				</label>
				<div className="grid gap-2.5 sm:grid-cols-2">
					<label htmlFor="transcript-date" className={LABEL}>
						Date de la réunion (facultatif)
						<input
							id="transcript-date"
							type="date"
							value={draft.meetingDate}
							onChange={(event) => set({ meetingDate: event.target.value })}
							className={CONTROL}
						/>
					</label>
					<label htmlFor="transcript-project" className={LABEL}>
						Projet (facultatif)
						<FormSelect
							id="transcript-project"
							value={draft.projectId}
							onChange={(event) => set({ projectId: event.target.value })}
							className={CONTROL}
						>
							<option value="">Aucun</option>
							{(projects.data?.items ?? []).map(({ project }) => (
								<option key={project.id} value={project.id}>
									{project.client
										? `${project.name} · ${project.client.name}`
										: project.name}
								</option>
							))}
						</FormSelect>
					</label>
				</div>
				<div>
					<Button type="submit" disabled={submit.isPending || pending !== null}>
						Déposer le transcript
					</Button>
				</div>
			</form>
		</Page>
	)
}
