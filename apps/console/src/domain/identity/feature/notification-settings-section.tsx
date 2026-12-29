import { type FormEvent, useState } from 'react'
import type { Schemas } from '#/api/api.client'
import { InlineAlert } from '#/components/layout/inline-alert'
import { Notice, useNotice } from '#/components/layout/notice'
import { SectionTitle } from '#/components/layout/section-title'
import { Button } from '#/components/ui/button'
import { Field } from '#/components/ui/field'
import { Input } from '#/components/ui/input'
import { Skeleton } from '#/components/ui/skeleton'
import { Switch } from '#/components/ui/switch'
import {
	useNotificationSettings,
	useSaveNotificationSettings,
} from '#/domain/identity/hooks/use-notification-settings'
import {
	bodyOf,
	type DraftErrors,
	draftOf,
	type NotificationDraft,
	validateDraft,
} from '#/domain/identity/notifications'

function saveError(error: unknown): string {
	const status = (error as { status?: number } | null)?.status
	if (status === 422) {
		return "Réglages refusés : vérifie l'adresse e-mail et l'identifiant Slack."
	}
	if (status === 403) return "Un agent n'a pas de notifications."
	return "L'enregistrement a échoué. Réessaie."
}

interface FormProps {
	settings: Schemas.NotificationSettingsResponse
	onSaved: () => void
}

function NotificationForm({ settings, onSaved }: FormProps) {
	const save = useSaveNotificationSettings()
	const [draft, setDraft] = useState<NotificationDraft>(() => draftOf(settings))
	const [errors, setErrors] = useState<DraftErrors>({})

	const set = <K extends keyof NotificationDraft>(
		key: K,
		value: NotificationDraft[K],
	) => setDraft((current) => ({ ...current, [key]: value }))

	const submit = (event: FormEvent) => {
		event.preventDefault()
		const found = validateDraft(draft)
		setErrors(found)
		if (found.email || found.slackUserId) return
		save.mutate({ body: bodyOf(draft) }, { onSuccess: onSaved })
	}

	return (
		<form onSubmit={submit} noValidate className="grid max-w-[620px] gap-5">
			<div className="grid gap-3">
				<h3 className="m-0 text-sm font-semibold">E-mail</h3>
				<Field label="Adresse e-mail" error={errors.email}>
					<Input
						type="email"
						autoComplete="email"
						spellCheck={false}
						placeholder="prenom@exemple.fr"
						value={draft.email}
						onChange={(event) => set('email', event.target.value)}
					/>
				</Field>
				<Switch
					label="Recevoir par e-mail"
					checked={draft.emailEnabled}
					onCheckedChange={(checked) => set('emailEnabled', checked)}
				/>
			</div>
			<div className="grid gap-3">
				<h3 className="m-0 text-sm font-semibold">Slack</h3>
				<Field
					label="Identifiant Slack"
					hint="Dans Slack : ton profil › ⋮ › « Copier l'ID du membre », par exemple U0123ABCD."
					error={errors.slackUserId}
				>
					<Input
						autoComplete="off"
						spellCheck={false}
						placeholder="U0123ABCD"
						value={draft.slackUserId}
						onChange={(event) => set('slackUserId', event.target.value)}
					/>
				</Field>
				<Switch
					label="Recevoir sur Slack"
					description="Les validations arrivent avec les boutons Approuver et Refuser."
					checked={draft.slackEnabled}
					onCheckedChange={(checked) => set('slackEnabled', checked)}
				/>
			</div>
			<div className="grid gap-3">
				<h3 className="m-0 text-sm font-semibold">Me prévenir pour</h3>
				<Switch
					label="Validations"
					description="Une validation attend ta décision."
					checked={draft.notifyApprovals}
					onCheckedChange={(checked) => set('notifyApprovals', checked)}
				/>
				<Switch
					label="Questions d'agent"
					description="Un agent attend ta réponse sur une carte."
					checked={draft.notifyQuestions}
					onCheckedChange={(checked) => set('notifyQuestions', checked)}
				/>
				<Switch
					label="Runs échoués"
					description="Un run que tu as lancé a échoué."
					checked={draft.notifyFailedRuns}
					onCheckedChange={(checked) => set('notifyFailedRuns', checked)}
				/>
			</div>
			<div className="grid gap-3">
				<h3 className="m-0 text-sm font-semibold">Confidentialité</h3>
				<Switch
					label="Inclure le contenu"
					description="Ajoute le résumé de la validation ou de la question, 500 caractères au plus."
					checked={draft.includeContent}
					onCheckedChange={(checked) => set('includeContent', checked)}
				/>
				{draft.includeContent ? (
					<InlineAlert tone="info">
						Les résumés des validations et des questions quitteront Matos pour
						Slack ou ta messagerie : n'active ce réglage que si ces services
						peuvent recevoir les données de tes cartes.
					</InlineAlert>
				) : (
					<p className="m-0 text-xs text-muted-foreground">
						Par défaut, seuls le titre de la carte et un lien vers Matos
						quittent Matos.
					</p>
				)}
			</div>
			{save.isError ? (
				<InlineAlert tone="danger">{saveError(save.error)}</InlineAlert>
			) : null}
			<div>
				<Button type="submit" disabled={save.isPending}>
					Enregistrer les notifications
				</Button>
			</div>
		</form>
	)
}

export function NotificationSettingsSection() {
	const query = useNotificationSettings()
	const [notice, notify] = useNotice()

	return (
		<section aria-labelledby="notifications-title">
			<SectionTitle
				id="notifications-title"
				title="Notifications"
				description="Ce qui t'attend, par e-mail ou sur Slack."
			/>
			<Notice message={notice} />
			{query.isError ? (
				<div role="alert">
					<p className="m-0 mb-3 text-[13px] text-muted-foreground">
						Impossible de charger tes notifications.
					</p>
					<Button variant="outline" onClick={() => void query.refetch()}>
						Réessayer
					</Button>
				</div>
			) : query.isPending ? (
				<output>
					<span className="sr-only">Chargement des notifications…</span>
					<Skeleton className="h-40 max-w-[620px] rounded-xl" />
				</output>
			) : (
				<NotificationForm
					key={query.data.updated_at ?? 'defaults'}
					settings={query.data}
					onSaved={() => notify('Notifications enregistrées')}
				/>
			)}
		</section>
	)
}
