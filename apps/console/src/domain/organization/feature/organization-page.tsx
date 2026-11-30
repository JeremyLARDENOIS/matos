import { type FormEvent, useEffect, useState } from 'react'
import { InlineAlert } from '#/components/layout/inline-alert'
import { Notice, useNotice } from '#/components/layout/notice'
import { Page } from '#/components/layout/page'
import { PageHeader } from '#/components/layout/page-header'
import { SectionCard } from '#/components/layout/section-card'
import { Button } from '#/components/ui/button'
import { Field } from '#/components/ui/field'
import { Input } from '#/components/ui/input'
import { Skeleton } from '#/components/ui/skeleton'
import { useIsAdmin } from '#/domain/identity/hooks/use-is-admin'
import {
	useAttachmentLimit,
	useSetAttachmentLimit,
} from '#/domain/organization/hooks/use-attachment-limit'
import { formatSize } from '#/domain/tasks/attachments'

const MIB = 1024 * 1024

function saveError(error: unknown): string {
	const status = (error as { status?: number } | null)?.status
	if (status === 422) {
		return 'Valeur refusée : elle doit rester au-dessus de 0 et sous le plafond du déploiement.'
	}
	return "L'enregistrement a échoué. Réessaie."
}

function isForbidden(error: unknown): boolean {
	return (error as { status?: number } | null)?.status === 403
}

export function OrganizationPage() {
	const limit = useAttachmentLimit()
	const save = useSetAttachmentLimit()
	const admin = useIsAdmin()
	const [message, notify] = useNotice()
	const [value, setValue] = useState('')
	const current = limit.data?.max_bytes
	const forbidden = save.isError && isForbidden(save.error)
	const editable = admin && !forbidden

	useEffect(() => {
		if (current !== undefined) setValue(String(Math.round(current / MIB)))
	}, [current])

	const mib = Number(value)
	const valid = Number.isFinite(mib) && mib >= 1

	const submit = (event: FormEvent) => {
		event.preventDefault()
		if (!valid) return
		save.mutate(
			{ body: { max_bytes: Math.round(mib * MIB) } },
			{ onSuccess: () => notify('Limite enregistrée') },
		)
	}

	return (
		<Page>
			<PageHeader title="Organisation" />
			<SectionCard
				title="Pièces jointes"
				description="Fichiers joints aux tâches et à leurs réponses"
			>
				{limit.isPending ? (
					<Skeleton className="h-8 w-48 rounded-md" />
				) : limit.isError || current === undefined ? (
					<InlineAlert tone="danger">
						Impossible de charger la limite.
					</InlineAlert>
				) : editable ? (
					<form
						onSubmit={submit}
						className="grid max-w-[360px] gap-2"
						noValidate
					>
						<Field
							label="Taille maximale par fichier (Mio)"
							hint="PDF, PNG, JPEG et WebP. Le plafond du déploiement s'applique en plus."
						>
							<Input
								type="number"
								min={1}
								step={1}
								inputMode="numeric"
								value={value}
								onChange={(event) => setValue(event.target.value)}
							/>
						</Field>
						{save.isError ? (
							<InlineAlert tone="danger">{saveError(save.error)}</InlineAlert>
						) : null}
						<div>
							<Button type="submit" disabled={save.isPending || !valid}>
								Enregistrer
							</Button>
						</div>
					</form>
				) : (
					<div className="grid gap-1">
						<p className="m-0 text-muted-foreground">
							Taille maximale par fichier
						</p>
						<p className="m-0 text-[15px] font-semibold">
							{formatSize(current)}
						</p>
						{forbidden ? (
							<InlineAlert tone="danger">
								Seuls les administrateurs peuvent changer cette limite.
							</InlineAlert>
						) : (
							<p className="m-0 text-xs text-muted-foreground">
								Seuls les administrateurs peuvent changer cette limite.
							</p>
						)}
					</div>
				)}
			</SectionCard>
			<Notice message={message} className="mt-2 w-fit" />
		</Page>
	)
}
