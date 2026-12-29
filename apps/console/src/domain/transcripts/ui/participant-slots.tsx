import { Plus, X } from 'lucide-react'
import { useRef } from 'react'
import { SectionCard } from '#/components/layout/section-card'
import { Button } from '#/components/ui/button'
import {
	emptySlot,
	type ParticipantSlot,
} from '#/domain/transcripts/participants'
import {
	sampleOf,
	type TranscriptLine,
} from '#/domain/transcripts/transcript-lines'
import { CONTROL, LABEL } from '#/domain/transcripts/ui/form-styles'
import { cn } from '#/lib/utils'

interface Props {
	slots: readonly ParticipantSlot[]
	lines: readonly TranscriptLine[]
	disabled: boolean
	onChange: (slots: ParticipantSlot[]) => void
}

function turnsLabel(turns: number): string {
	return `${turns} prise${turns > 1 ? 's' : ''} de parole`
}

export function ParticipantSlots({ slots, lines, disabled, onChange }: Props) {
	const added = useRef<string | null>(null)
	const voices = slots.filter((slot) => slot.voice !== null).length

	const patch = (id: string, change: Partial<ParticipantSlot>) =>
		onChange(
			slots.map((slot) => (slot.id === id ? { ...slot, ...change } : slot)),
		)

	const add = () => {
		const slot = emptySlot(slots)
		added.current = slot.id
		onChange([...slots, slot])
	}

	return (
		<SectionCard
			title="Participants (facultatif)"
			description={
				voices > 0
					? `${voices} voix détectée${voices > 1 ? 's' : ''}`
					: undefined
			}
			flush
			className="mb-0"
		>
			{slots.length === 0 ? (
				<p className="m-0 px-3 pt-3 text-xs text-muted-foreground">
					Dis qui parle et avec quel rôle : les agents s’en servent pour
					comprendre qui demande et qui décide.
				</p>
			) : (
				<ul className="m-0 grid list-none divide-y p-0">
					{slots.map((slot) => {
						const sample =
							slot.voice === null ? null : sampleOf(lines, slot.voice)
						const removable = sample === null || sample.turns === 0
						return (
							<li key={slot.id} className="px-3 py-2.5">
								<fieldset
									disabled={disabled}
									className="m-0 grid min-w-0 gap-2 border-0 p-0"
								>
									<legend className="sr-only">{slot.label}</legend>
									<div className="flex items-start justify-between gap-2">
										<div className="min-w-0 text-xs">
											<span className="font-medium">{slot.label}</span>
											{sample ? (
												<span className="text-muted-foreground">
													{` · ${turnsLabel(sample.turns)}`}
												</span>
											) : null}
											{sample?.quote ? (
												<p className="m-0 mt-0.5 line-clamp-2 text-muted-foreground">
													{`« ${sample.quote} »`}
												</p>
											) : null}
										</div>
										{removable ? (
											<Button
												type="button"
												size="sm"
												variant="ghost"
												aria-label={`Retirer ${slot.name.trim() || slot.label}`}
												onClick={() =>
													onChange(slots.filter(({ id }) => id !== slot.id))
												}
											>
												<X aria-hidden="true" className="size-3.5" />
												Retirer
											</Button>
										) : null}
									</div>
									<div className="grid gap-2.5 sm:grid-cols-2">
										<label htmlFor={`${slot.id}-name`} className={LABEL}>
											Nom
											<input
												id={`${slot.id}-name`}
												ref={(node) => {
													if (node && added.current === slot.id) {
														added.current = null
														node.focus()
													}
												}}
												autoComplete="off"
												placeholder="Prénom et nom"
												value={slot.name}
												onChange={(event) =>
													patch(slot.id, { name: event.target.value })
												}
												className={CONTROL}
											/>
										</label>
										<label htmlFor={`${slot.id}-role`} className={LABEL}>
											Rôle
											<input
												id={`${slot.id}-role`}
												autoComplete="off"
												placeholder="Fonction et entreprise"
												value={slot.role}
												onChange={(event) =>
													patch(slot.id, { role: event.target.value })
												}
												className={CONTROL}
											/>
										</label>
									</div>
								</fieldset>
							</li>
						)
					})}
				</ul>
			)}
			<div className={cn('px-3 py-2.5', slots.length > 0 && 'border-t')}>
				<Button
					type="button"
					size="sm"
					variant="outline"
					disabled={disabled}
					onClick={add}
				>
					<Plus aria-hidden="true" className="size-3.5" />
					Ajouter un participant
				</Button>
			</div>
		</SectionCard>
	)
}
