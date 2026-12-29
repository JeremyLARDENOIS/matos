import { createFileRoute } from '@tanstack/react-router'
import { TranscriptPage } from '#/domain/transcripts/feature/transcript-page'

export const Route = createFileRoute('/_app/transcripts/nouveau')({
	component: TranscriptPage,
})
