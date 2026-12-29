import type { Schemas } from '#/api/api.client'
import {
	detectedSlots,
	manualSlots,
	type ParticipantSlot,
	participantsOf,
	validateSlots,
	voiceLabel,
} from '#/domain/transcripts/participants'
import {
	editLines,
	plainLines,
	renderLines,
	type TranscriptLine,
} from '#/domain/transcripts/transcript-lines'
import {
	validateBody,
	validateTitle,
} from '#/domain/transcripts/transcript-rules'

export interface TranscriptDraft {
	title: string
	lines: TranscriptLine[]
	meetingDate: string
	participants: ParticipantSlot[]
	projectId: string
}

export const EMPTY_DRAFT: TranscriptDraft = {
	title: '',
	lines: [],
	meetingDate: '',
	participants: [],
	projectId: '',
}

export function bodyOf(draft: TranscriptDraft): string {
	return renderLines(draft.lines, voiceLabel(draft.participants))
}

export function withBody(
	draft: TranscriptDraft,
	body: string,
): TranscriptDraft {
	return {
		...draft,
		lines:
			draft.lines.length === 0
				? plainLines(body)
				: editLines(draft.lines, body, voiceLabel(draft.participants)),
	}
}

export function withTranscript(
	draft: TranscriptDraft,
	lines: TranscriptLine[],
	slots: ParticipantSlot[] = detectedSlots(lines),
): TranscriptDraft {
	return {
		...draft,
		lines,
		participants: [...slots, ...manualSlots(draft.participants)],
	}
}

export function validateDraft(draft: TranscriptDraft): string | undefined {
	return (
		validateTitle(draft.title) ??
		validateBody(bodyOf(draft)) ??
		validateSlots(draft.participants)
	)
}

export function submitBody(
	draft: TranscriptDraft,
	projects: ReadonlyArray<Schemas.ProjectResponse>,
): Schemas.SubmitTranscriptRequest {
	const project = projects.find((entry) => entry.id === draft.projectId)
	const participants = participantsOf(draft.participants)
	return {
		title: draft.title.trim(),
		body: bodyOf(draft),
		...(draft.meetingDate ? { meeting_date: draft.meetingDate } : {}),
		...(participants.length > 0 ? { participants } : {}),
		...(project
			? {
					project_id: project.id,
					...(project.client ? { client_id: project.client.id } : {}),
				}
			: {}),
	}
}

export function isRunActive(status: Schemas.RunStatusResponse): boolean {
	return status === 'queued' || status === 'running' || status === 'paused'
}

export function proposedOf(
	cards: ReadonlyArray<Schemas.CardResponse>,
	transcriptId: string,
): Schemas.CardResponse[] {
	return cards.filter(
		(card) =>
			card.column === 'proposed' &&
			card.provenance?.transcript_id === transcriptId,
	)
}

export function runStatusLabel(status: Schemas.RunStatusResponse): string {
	switch (status) {
		case 'queued':
			return 'En attente'
		case 'running':
			return 'Analyse en cours'
		case 'paused':
			return 'En pause'
		case 'succeeded':
			return 'Analyse terminée'
		case 'failed':
			return 'Analyse échouée'
		case 'cancelled':
			return 'Analyse annulée'
	}
}
