import { type FormEvent, useState } from 'react'
import type { Schemas } from '#/api/api.client'
import { InlineAlert } from '#/components/layout/inline-alert'
import { Button } from '#/components/ui/button'
import {
	Dialog,
	DialogContent,
	DialogDescription,
	DialogFooter,
	DialogHeader,
	DialogTitle,
} from '#/components/ui/dialog'
import { Field } from '#/components/ui/field'
import { Input } from '#/components/ui/input'
import { Textarea } from '#/components/ui/textarea'
import { OVERRIDE_REASON_MAX, overrideRequestOf } from '#/domain/audit/model'
import { useMoney } from '#/domain/organization/hooks/use-money'

interface Props {
	label: string
	pending: boolean
	error: string | null
	onSubmit: (request: Schemas.GrantOverrideRequest) => void
	onClose: () => void
}

export function OverrideDialog({
	label,
	pending,
	error,
	onSubmit,
	onClose,
}: Props) {
	const money = useMoney()
	const [amount, setAmount] = useState('')
	const [reason, setReason] = useState('')
	const [invalid, setInvalid] = useState<string | null>(null)

	const submit = (event: FormEvent<HTMLFormElement>) => {
		event.preventDefault()
		const result = overrideRequestOf(amount, reason, money)
		if (!result.ok) {
			setInvalid(result.reason)
			return
		}
		setInvalid(null)
		onSubmit(result.request)
	}

	return (
		<Dialog
			open
			onOpenChange={(next) => {
				if (!next && !pending) onClose()
			}}
		>
			<DialogContent>
				<form onSubmit={submit} className="flex flex-col gap-4" noValidate>
					<DialogHeader>
						<DialogTitle>Accorder une dérogation</DialogTitle>
						<DialogDescription>
							Relève le plafond du budget « {label} ». Les runs en pause à cause
							de ce budget reprennent.
						</DialogDescription>
					</DialogHeader>
					<Field label={`Montant supplémentaire (${money.currency})`} required>
						<Input
							inputMode="decimal"
							value={amount}
							disabled={pending}
							onChange={(event) => setAmount(event.target.value)}
						/>
					</Field>
					<Field
						label="Motif"
						required
						count={reason.length}
						max={OVERRIDE_REASON_MAX}
					>
						<Textarea
							value={reason}
							disabled={pending}
							onChange={(event) => setReason(event.target.value)}
						/>
					</Field>
					{invalid || error ? (
						<InlineAlert tone="danger">{invalid ?? error}</InlineAlert>
					) : null}
					<DialogFooter>
						<Button
							type="button"
							variant="outline"
							disabled={pending}
							onClick={onClose}
						>
							Annuler
						</Button>
						<Button type="submit" disabled={pending}>
							{pending ? 'Envoi…' : 'Accorder'}
						</Button>
					</DialogFooter>
				</form>
			</DialogContent>
		</Dialog>
	)
}
