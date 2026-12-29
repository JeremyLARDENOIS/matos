import {
	plainLines,
	type TranscriptLine,
} from '#/domain/transcripts/transcript-lines'

export const ACCEPTED_EXTENSIONS = ['.txt', '.md', '.vtt', '.srt'] as const
export const AUDIO_EXTENSIONS = [
	'.mp3',
	'.m4a',
	'.wav',
	'.webm',
	'.ogg',
	'.aac',
] as const
export const PDF_EXTENSIONS = ['.pdf'] as const
export const ACCEPTED_FILE_EXTENSIONS = [
	...ACCEPTED_EXTENSIONS,
	...PDF_EXTENSIONS,
	...AUDIO_EXTENSIONS,
] as const
export const MAX_FILE_BYTES = 5 * 1024 * 1024
export const MAX_AUDIO_BYTES = 25 * 1024 * 1024
export const MAX_PDF_BYTES = 25 * 1024 * 1024

interface Cue {
	speaker: string | null
	text: string
}

const TIMESTAMP = /-->/
const VOICE_TAG = /<v(?:\.[^\s>]*)?\s+([^>]*)>/
const ANY_TAG = /<[^>]*>/g
const SRT_MARKUP = /\{\\[^}]*\}/g

export function fileExtension(fileName: string): string {
	const dot = fileName.lastIndexOf('.')
	return dot < 0 ? '' : fileName.slice(dot).toLowerCase()
}

export function titleFromFileName(fileName: string): string {
	const dot = fileName.lastIndexOf('.')
	return (dot > 0 ? fileName.slice(0, dot) : fileName).trim()
}

export function isAudioFile(fileName: string): boolean {
	const extension = fileExtension(fileName)
	return AUDIO_EXTENSIONS.some((audio) => audio === extension)
}

export function isPdfFile(fileName: string): boolean {
	return PDF_EXTENSIONS.some((pdf) => pdf === fileExtension(fileName))
}

export function validateTranscriptFile(file: {
	name: string
	size: number
}): string | undefined {
	const extension = fileExtension(file.name)
	if (!ACCEPTED_FILE_EXTENSIONS.some((accepted) => accepted === extension)) {
		return 'Format non pris en charge : utilise un fichier .txt, .md, .vtt, .srt, .pdf, .mp3, .m4a, .wav, .webm, .ogg ou .aac.'
	}
	if (isPdfFile(file.name)) {
		return file.size > MAX_PDF_BYTES ? 'Le fichier dépasse 25 Mo.' : undefined
	}
	if (isAudioFile(file.name)) {
		return file.size > MAX_AUDIO_BYTES ? 'Le fichier dépasse 25 Mo.' : undefined
	}
	if (file.size > MAX_FILE_BYTES) {
		return 'Le fichier dépasse 5 Mo.'
	}
	return undefined
}

export function importTranscript(
	fileName: string,
	content: string,
): TranscriptLine[] {
	const text = content.replace(/^﻿/, '')
	switch (fileExtension(fileName)) {
		case '.vtt':
			return fromCues(cuesOf(text, 'vtt'))
		case '.srt':
			return fromCues(cuesOf(text, 'srt'))
		default:
			return plainLines(text)
	}
}

function decode(value: string): string {
	return value
		.replace(/&nbsp;/g, ' ')
		.replace(/&lt;/g, '<')
		.replace(/&gt;/g, '>')
		.replace(/&amp;/g, '&')
}

function clean(value: string): string {
	return decode(value.replace(ANY_TAG, '').replace(SRT_MARKUP, ''))
		.replace(/\s+/g, ' ')
		.trim()
}

function speakerCues(raw: string): Cue[] {
	const parts = raw.split(new RegExp(VOICE_TAG.source, 'g'))
	const cues: Cue[] = [{ speaker: null, text: clean(parts[0] ?? '') }]
	for (let index = 1; index < parts.length; index += 2) {
		cues.push({
			speaker: decode(parts[index] ?? '').trim() || null,
			text: clean(parts[index + 1] ?? ''),
		})
	}
	return cues
}

function cuesOf(text: string, format: 'vtt' | 'srt'): Cue[] {
	const blocks = text
		.replace(/\r\n?/g, '\n')
		.split(/\n(?:[ \t]*\n)+/)
		.map((block) => block.split('\n'))
	const cues: Cue[] = []
	for (const lines of blocks) {
		const timestamp = lines.findIndex((line) => TIMESTAMP.test(line))
		if (timestamp < 0) continue
		if (format === 'vtt' && /^(NOTE|STYLE|REGION)(\s|$)/.test(lines[0] ?? '')) {
			continue
		}
		const raw = lines.slice(timestamp + 1).join(' ')
		cues.push(...speakerCues(raw))
	}
	return cues.filter((cue) => cue.text !== '')
}

function fromCues(cues: Cue[]): TranscriptLine[] {
	const merged: Cue[] = []
	for (const cue of cues) {
		const last = merged[merged.length - 1]
		if (last && cue.speaker !== null && last.speaker === cue.speaker) {
			last.text = `${last.text} ${cue.text}`
		} else {
			merged.push({ ...cue })
		}
	}
	return merged.map((cue) => ({ voice: cue.speaker, text: cue.text }))
}
