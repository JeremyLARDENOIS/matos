import { ShieldCheck } from 'lucide-react'
import { useId, useState } from 'react'
import { Button } from '#/components/ui/button'
import {
	Dialog,
	DialogContent,
	DialogDescription,
	DialogFooter,
	DialogHeader,
	DialogTitle,
	DialogTrigger,
} from '#/components/ui/dialog'
import {
	type AuthorizeTarget,
	DEFAULT_ENVELOPE_CALLS,
	DEFAULT_ENVELOPE_MINUTES,
	ENVELOPE_DURATIONS,
	MAX_ENVELOPE_CALLS,
	parseEnvelopeCalls,
} from '#/domain/approvals/model'
import { cn } from '#/lib/utils'

export interface Authorization {
	maxCalls: number
	expiresInMinutes: number
}

interface Props {
	title: string
	target: AuthorizeTarget
	busy: boolean
	onConfirm: (authorization: Authorization) => void
}

export function AuthorizeDialog({ title, target, busy, onConfirm }: Props) {
	const [open, setOpen] = useState(false)
	const [calls, setCalls] = useState(String(DEFAULT_ENVELOPE_CALLS))
	const [minutes, setMinutes] = useState(DEFAULT_ENVELOPE_MINUTES)
	const callsId = useId()
	const parsed = parseEnvelopeCalls(calls)

	return (
		<Dialog open={open} onOpenChange={setOpen}>
			<DialogTrigger asChild>
				<Button
					type="button"
					size="sm"
					variant="outline"
					disabled={busy}
					aria-label={`Approuver et autoriser les prochains appels : ${title}`}
				>
					<ShieldCheck aria-hidden="true" className="size-3.5" />
					Approuver et autoriser les prochains appels
				</Button>
			</DialogTrigger>
			<DialogContent>
				<DialogHeader>
					<DialogTitle>Autoriser les prochains appels</DialogTitle>
					<DialogDescription>
						Cette demande est approuvée, puis les prochains appels de l'outil{' '}
						<code className="font-mono text-foreground">{target.tool}</code> par
						cet agent passent sans nouvelle validation, dans la limite choisie.
					</DialogDescription>
				</DialogHeader>
				<div className="grid gap-3">
					<label
						htmlFor={callsId}
						className="grid gap-1 text-xs text-muted-foreground"
					>
						Nombre d'appels (1 à {MAX_ENVELOPE_CALLS})
						<input
							id={callsId}
							type="number"
							min={1}
							max={MAX_ENVELOPE_CALLS}
							value={calls}
							onChange={(event) => setCalls(event.target.value)}
							aria-invalid={parsed === null}
							className="w-32 rounded-sm border bg-background px-[9px] py-1.5 text-[13px] text-foreground outline-none focus-visible:border-primary"
						/>
					</label>
					<fieldset className="m-0 grid gap-1 border-0 p-0">
						<legend className="mb-1 p-0 text-xs text-muted-foreground">
							Durée
						</legend>
						<div className="flex gap-1.5">
							{ENVELOPE_DURATIONS.map((duration) => (
								<button
									key={duration.minutes}
									type="button"
									aria-pressed={duration.minutes === minutes}
									onClick={() => setMinutes(duration.minutes)}
									className={cn(
										'rounded-md border px-3 py-1.5 text-[13px] hover:bg-secondary',
										'aria-pressed:border-primary aria-pressed:bg-secondary aria-pressed:font-medium',
									)}
								>
									{duration.label}
								</button>
							))}
						</div>
					</fieldset>
					{parsed === null ? (
						<p className="m-0 text-xs text-signal-danger">
							Le nombre d'appels doit être un entier entre 1 et{' '}
							{MAX_ENVELOPE_CALLS}.
						</p>
					) : null}
				</div>
				<DialogFooter>
					<Button
						type="button"
						variant="outline"
						onClick={() => setOpen(false)}
					>
						Annuler
					</Button>
					<Button
						type="button"
						disabled={busy || parsed === null}
						onClick={() => {
							if (parsed === null) return
							setOpen(false)
							onConfirm({ maxCalls: parsed, expiresInMinutes: minutes })
						}}
					>
						Approuver et autoriser
					</Button>
				</DialogFooter>
			</DialogContent>
		</Dialog>
	)
}
