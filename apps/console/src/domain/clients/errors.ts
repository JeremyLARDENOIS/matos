export function clientErrorMessage(error: unknown): string {
	const status = (error as { status?: number } | null)?.status
	if (status === 409) return 'Un client porte déjà ce nom.'
	if (status === 403) return "Tu n'as pas le droit de modifier les clients."
	if (status === 422) return 'Les informations du client sont invalides.'
	return "L'enregistrement a échoué. Réessaie."
}
