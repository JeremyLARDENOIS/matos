import type { Schemas } from '#/api/api.client'

export type Runner = Schemas.RunnerResponse
export type RunnerSession = Schemas.SessionResponse

/** La clé de la configuration d'un agent qui l'attache à un runner. */
export const RUNNER_KEY = 'runner_id'

export const START_RUNNER_COMMAND = 'RUNNER_ID=mon-poste matos-runner'

const CLI_LABELS: Readonly<Record<string, string>> = {
	claude: 'Claude Code',
	codex: 'Codex',
}

export function cliLabel(cli: string): string {
	return CLI_LABELS[cli] ?? cli
}

export function signedInLabel(signedIn: boolean | null | undefined): string {
	if (signedIn === true) return 'connecté'
	if (signedIn === false) return 'non connecté'
	return 'connexion inconnue'
}

const SESSION_STATUS: Readonly<Record<string, string>> = {
	active: 'Active',
	closed: 'Close',
	lost: 'Perdue',
}

export function sessionStatusLabel(status: string): string {
	return SESSION_STATUS[status] ?? status
}

/**
 * La session active de la tâche : celle de l'agent assigné s'il en a une,
 * sinon la plus récente des sessions actives.
 */
export function activeSessionOf(
	sessions: ReadonlyArray<RunnerSession>,
	agentId: string | null,
): RunnerSession | undefined {
	const active = sessions.filter((session) => session.status === 'active')
	return active.find((session) => session.agent_id === agentId) ?? active[0]
}

export interface RunnerOption {
	value: string
	label: string
}

export const AUTOMATIC_RUNNER = 'Automatique (le seul runner en ligne)'

/**
 * Les choix du runner d'un agent : « Automatique » (aucun réglage), puis les
 * runners connus ; un runner réglé mais jamais annoncé reste choisi.
 */
export function runnerOptions(
	runners: ReadonlyArray<Runner>,
	current: string,
): ReadonlyArray<RunnerOption> {
	const known = runners.map((runner) => ({
		value: runner.id,
		label: `${runner.name} (${runner.id}) · ${runner.online ? 'en ligne' : 'hors ligne'}`,
	}))
	const unknown =
		current !== '' && !runners.some((runner) => runner.id === current)
			? [{ value: current, label: `${current} · jamais annoncé` }]
			: []
	return [{ value: '', label: AUTOMATIC_RUNNER }, ...unknown, ...known]
}
