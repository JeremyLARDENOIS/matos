import type { Schemas } from '#/api/api.client'

export type NotificationDraft = {
	email: string
	emailEnabled: boolean
	slackUserId: string
	slackEnabled: boolean
	notifyApprovals: boolean
	notifyQuestions: boolean
	notifyFailedRuns: boolean
	includeContent: boolean
}

export const SLACK_USER_ID = /^[UW][A-Z0-9]{8,11}$/
const EMAIL =
	/^[^\s@<>()[\],;:\\"]+@[^\s@<>()[\],;:\\"]+\.[^\s@<>()[\],;:\\"]+$/

export function draftOf(
	settings: Schemas.NotificationSettingsResponse,
): NotificationDraft {
	return {
		email: settings.email ?? '',
		emailEnabled: settings.email_enabled,
		slackUserId: settings.slack_user_id ?? '',
		slackEnabled: settings.slack_enabled,
		notifyApprovals: settings.notify_approvals,
		notifyQuestions: settings.notify_questions,
		notifyFailedRuns: settings.notify_failed_runs,
		includeContent: settings.include_content,
	}
}

export interface DraftErrors {
	email?: string
	slackUserId?: string
}

export function validateDraft(draft: NotificationDraft): DraftErrors {
	const errors: DraftErrors = {}
	const email = draft.email.trim()
	const slack = draft.slackUserId.trim()
	if (email !== '' && !EMAIL.test(email)) {
		errors.email = 'Adresse e-mail invalide.'
	} else if (draft.emailEnabled && email === '') {
		errors.email = "Renseigne l'adresse pour activer l'e-mail."
	}
	if (slack !== '' && !SLACK_USER_ID.test(slack)) {
		errors.slackUserId =
			'Identifiant Slack invalide : U ou W suivi de 8 à 11 majuscules ou chiffres.'
	} else if (draft.slackEnabled && slack === '') {
		errors.slackUserId = "Renseigne l'identifiant pour activer Slack."
	}
	return errors
}

export function bodyOf(
	draft: NotificationDraft,
): Schemas.UpdateNotificationSettingsRequest {
	const email = draft.email.trim()
	const slack = draft.slackUserId.trim()
	return {
		email: email === '' ? null : email,
		email_enabled: draft.emailEnabled,
		slack_user_id: slack === '' ? null : slack,
		slack_enabled: draft.slackEnabled,
		notify_approvals: draft.notifyApprovals,
		notify_questions: draft.notifyQuestions,
		notify_failed_runs: draft.notifyFailedRuns,
		include_content: draft.includeContent,
	}
}
