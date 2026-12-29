import {
	type TranscriptLine,
	voicesOf,
} from '#/domain/transcripts/transcript-lines'

export const PARTICIPANTS_MAX = 50
export const PARTICIPANT_MAX_LENGTH = 100

export interface ParticipantSlot {
	id: string
	voice: string | null
	label: string
	name: string
	role: string
}

export interface Participant {
	name: string
	role?: string
}

const MANUAL = 'manual-'

function clean(value: string): string {
	return value.replace(/\s+/g, ' ').trim()
}

function cleanName(value: string): string {
	return clean(value.replace(/,/g, ' '))
}

function isFilled(slot: ParticipantSlot): boolean {
	return clean(slot.name) !== '' || clean(slot.role) !== ''
}

function voiceSlot(voice: string, label: string, name: string) {
	return { id: `voice-${voice}`, voice, label, name, role: '' }
}

export function detectedSlots(
	lines: readonly TranscriptLine[],
): ParticipantSlot[] {
	return voicesOf(lines).map((voice, index) =>
		voiceSlot(voice, `Intervenant ${index + 1}`, ''),
	)
}

export function namedSlots(
	lines: readonly TranscriptLine[],
): ParticipantSlot[] {
	return voicesOf(lines).map((voice) => voiceSlot(voice, voice, voice))
}

export function manualSlots(
	slots: readonly ParticipantSlot[],
): ParticipantSlot[] {
	return slots.filter((slot) => slot.voice === null && isFilled(slot))
}

export function emptySlot(slots: readonly ParticipantSlot[]): ParticipantSlot {
	const last = slots.reduce(
		(highest, slot) =>
			slot.id.startsWith(MANUAL)
				? Math.max(highest, Number(slot.id.slice(MANUAL.length)))
				: highest,
		0,
	)
	return {
		id: `${MANUAL}${last + 1}`,
		voice: null,
		label: 'Participant',
		name: '',
		role: '',
	}
}

export function voiceLabel(
	slots: readonly ParticipantSlot[],
): (voice: string) => string {
	const labels = new Map(
		slots.flatMap((slot) =>
			slot.voice === null
				? []
				: [[slot.voice, clean(slot.name) || slot.label] as const],
		),
	)
	return (voice) => labels.get(voice) ?? voice
}

export function participantsOf(
	slots: readonly ParticipantSlot[],
): Participant[] {
	const merged = new Map<string, Participant>()
	for (const slot of slots.filter(isFilled)) {
		const role = clean(slot.role)
		const name = cleanName(slot.name) || cleanName(slot.label)
		const known = merged.get(name.toLowerCase())
		if (!known) {
			merged.set(name.toLowerCase(), role ? { name, role } : { name })
		} else if (role && !known.role) {
			known.role = role
		}
	}
	return [...merged.values()]
}

export function validateSlots(
	slots: readonly ParticipantSlot[],
): string | undefined {
	if (
		slots.some(
			(slot) =>
				slot.voice === null && isFilled(slot) && cleanName(slot.name) === '',
		)
	) {
		return 'Donne un nom à chaque participant ajouté, ou retire-le.'
	}
	const participants = participantsOf(slots)
	if (participants.length > PARTICIPANTS_MAX) {
		return `Pas plus de ${PARTICIPANTS_MAX} participants.`
	}
	if (
		participants.some(({ name }) => [...name].length > PARTICIPANT_MAX_LENGTH)
	) {
		return `Un nom ne doit pas dépasser ${PARTICIPANT_MAX_LENGTH} caractères.`
	}
	if (
		participants.some(
			({ role }) => [...(role ?? '')].length > PARTICIPANT_MAX_LENGTH,
		)
	) {
		return `Un rôle ne doit pas dépasser ${PARTICIPANT_MAX_LENGTH} caractères.`
	}
	return undefined
}
