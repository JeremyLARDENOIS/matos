import type { Schemas } from '#/api/api.client'
import type { SevTone } from '#/domain/audit/ui/sev'
import {
	centsToMoney,
	formatCents,
	formatDateLong,
	formatDay,
	formatDurationPadded,
	formatTime,
	formatWeekday,
	type Money,
	moneyToCents,
	USD_MONEY,
} from '#/lib/format'

export type AuditEvent = Schemas.AuditEventResponse
export type Severity = Schemas.SeverityDto
export type RunStatus = Schemas.RunStatusResponse
export type Budget = Schemas.BudgetResponse

export interface AgentRef {
	id: string
	name: string
}

export const SEVERITIES: Readonly<
	Record<Severity, { label: string; tone: SevTone }>
> = {
	critical: { label: 'Critique', tone: 'crit' },
	warning: { label: 'Avertissement', tone: 'warn' },
	info: { label: 'Information', tone: 'info' },
	success: { label: 'Succès', tone: 'ok' },
	created: { label: 'Création', tone: 'vio' },
}

export const RUN_STATUSES: ReadonlyArray<{
	status: RunStatus
	label: string
	tone: SevTone
}> = [
	{ status: 'queued', label: 'en file', tone: 'info' },
	{ status: 'running', label: 'en cours', tone: 'vio' },
	{ status: 'paused', label: 'en pause', tone: 'warn' },
	{ status: 'succeeded', label: 'terminée', tone: 'ok' },
	{ status: 'failed', label: 'échec', tone: 'crit' },
	{ status: 'cancelled', label: 'annulée', tone: 'warn' },
]

export function runStatusOf(status: RunStatus, pausedReason?: string | null) {
	const found = RUN_STATUSES.find((item) => item.status === status) ?? {
		status,
		label: status,
		tone: 'info' as const,
	}
	return status === 'paused' && pausedReason === 'budget'
		? { ...found, label: 'En pause : budget atteint' }
		: found
}

export function runAgent(run: Schemas.RunResponse): AgentRef | null {
	return run.agent ? { id: run.agent.id, name: run.agent.name } : null
}

export function runDuration(
	run: Schemas.RunResponse,
	now: number = Date.now(),
): string {
	if (!run.started_at) return '–'
	const end = run.finished_at ? Date.parse(run.finished_at) : now
	const seconds = Math.max(
		0,
		Math.round((end - Date.parse(run.started_at)) / 1000),
	)
	if (Number.isNaN(seconds)) return '–'
	return formatDurationPadded(seconds)
}

export interface MonthWindow {
	from: string
	to: string
}

export function monthWindow(now: Date): MonthWindow {
	const year = now.getUTCFullYear()
	const month = now.getUTCMonth()
	return {
		from: new Date(Date.UTC(year, month, 1)).toISOString(),
		to: new Date(Date.UTC(year, month + 1, 1)).toISOString(),
	}
}

export function initials(name: string): string {
	const words = name.trim().split(/\s+/).filter(Boolean)
	const letters = words.length > 1 ? [words[0], words.at(-1)] : [name.trim()]
	return letters
		.map((word) => (word ?? '').slice(0, words.length > 1 ? 1 : 2))
		.join('')
		.toUpperCase()
}

export const dateOf = (iso: string): string => formatDateLong(iso)

export const timeOf = (iso: string): string => formatTime(iso)

export interface DayGroup {
	day: string
	events: ReadonlyArray<AuditEvent>
}

/** Regroupe des événements déjà triés par jour local, dans l'ordre reçu. */
export function groupByDay(events: ReadonlyArray<AuditEvent>): DayGroup[] {
	const groups: { day: string; events: AuditEvent[] }[] = []
	for (const event of events) {
		const day = formatWeekday(event.occurred_at)
		const last = groups.at(-1)
		if (last?.day === day) last.events.push(event)
		else groups.push({ day, events: [event] })
	}
	return groups
}

const MICROS_PER_CENT = 10_000

export const microsToCents = (micros: number): number =>
	Math.round(micros / MICROS_PER_CENT)

export { formatCents }

export interface BudgetDraft {
	/** `null` pour le budget de l'organisation. */
	agentId: string | null
	memberSubject?: string
	label: string
	limit: string
	threshold: string
}

export const isOrganizationDraft = (draft: BudgetDraft): boolean =>
	draft.agentId === null && draft.memberSubject === undefined

export const draftKey = (draft: BudgetDraft): string =>
	draft.memberSubject !== undefined
		? `member:${draft.memberSubject}`
		: (draft.agentId ?? 'organization')

export const budgetLabel = (budget: Budget): string => {
	if (budget.scope === 'organization') return 'Organisation'
	if (budget.scope === 'member')
		return `${budget.member_name ?? budget.member_subject ?? 'Membre'} (membre)`
	return budget.agent_name ?? 'Agent'
}

export function draftsOf(
	budgets: ReadonlyArray<Budget>,
	money: Money = USD_MONEY,
): BudgetDraft[] {
	return budgets.map((budget) => ({
		agentId: budget.scope === 'agent' ? (budget.agent_id ?? null) : null,
		...(budget.scope === 'member' && budget.member_subject
			? { memberSubject: budget.member_subject }
			: {}),
		label: budgetLabel(budget),
		limit: String(
			Math.round(centsToMoney(budget.monthly_limit_cents, money) * 100) / 100,
		),
		threshold: String(budget.alert_threshold_percent),
	}))
}

export type DraftResult =
	| { ok: true; request: Schemas.SaveBudgetsRequest }
	| { ok: false; reason: string }

function parseLimit(value: string, money: Money): number | null {
	const amount = Number(value.replace(',', '.').trim())
	if (!value.trim() || !Number.isFinite(amount) || amount < 0) return null
	return moneyToCents(amount, money)
}

function parseThreshold(value: string): number | null | undefined {
	if (!value.trim()) return undefined
	const percent = Number(value.trim())
	return Number.isInteger(percent) && percent >= 1 && percent <= 100
		? percent
		: null
}

/** Construit la requête `PUT /budgets`, qui remplace l'ensemble des budgets. */
export function saveRequestOf(
	drafts: ReadonlyArray<BudgetDraft>,
	money: Money = USD_MONEY,
): DraftResult {
	let organization: Schemas.LimitRequest | null = null
	const agents: Schemas.AgentLimitRequest[] = []
	const members: Schemas.MemberLimitRequest[] = []
	for (const draft of drafts) {
		const cents = parseLimit(draft.limit, money)
		if (cents === null)
			return { ok: false, reason: `Montant invalide pour ${draft.label}.` }
		const threshold = parseThreshold(draft.threshold)
		if (threshold === null)
			return {
				ok: false,
				reason: `Seuil d'alerte invalide pour ${draft.label} (1 à 100 %).`,
			}
		const limit: Schemas.LimitRequest = {
			monthly_limit_cents: cents,
			...(threshold === undefined
				? {}
				: { alert_threshold_percent: threshold }),
		}
		if (draft.memberSubject !== undefined)
			members.push({ member_subject: draft.memberSubject, ...limit })
		else if (draft.agentId === null) organization = limit
		else agents.push({ agent_id: draft.agentId, ...limit })
	}
	return { ok: true, request: { organization, agents, members } }
}

export type OverrideResult =
	| { ok: true; request: Schemas.GrantOverrideRequest }
	| { ok: false; reason: string }

export const OVERRIDE_REASON_MAX = 500

export function overrideRequestOf(
	amount: string,
	reason: string,
	money: Money = USD_MONEY,
): OverrideResult {
	const dollars = Number(amount.replace(',', '.').trim())
	const cents = moneyToCents(dollars, money)
	if (!amount.trim() || !Number.isFinite(dollars) || cents < 1)
		return { ok: false, reason: 'Montant invalide : il doit dépasser 0.' }
	const text = reason.trim()
	if (text.length < 1 || text.length > OVERRIDE_REASON_MAX)
		return {
			ok: false,
			reason: `Motif requis (1 à ${OVERRIDE_REASON_MAX} caractères).`,
		}
	return { ok: true, request: { extra_cents: cents, reason: text } }
}

export function describeOverrideError(error: unknown): string {
	const status = (error as { status?: number } | null)?.status
	if (status === 403)
		return 'Seuls les administrateurs de Matos peuvent accorder une dérogation.'
	if (status === 404) return "Ce budget n'existe plus. Recharge la page."
	if (status === 422)
		return 'Dérogation refusée par le serveur : vérifie le montant et le motif.'
	return "La dérogation n'a pas pu être accordée."
}

export function describeBudgetError(error: unknown): string {
	const status = (error as { status?: number } | null)?.status
	if (status === 403)
		return 'Seuls les administrateurs de Matos peuvent modifier les budgets.'
	if (status === 422)
		return 'Budgets refusés par le serveur : vérifie les montants.'
	return "Les budgets n'ont pas pu être enregistrés."
}

export interface EventDecision {
	label: string
	tone: SevTone
}

const APPROVAL_DECISIONS: Readonly<Record<string, EventDecision>> = {
	approved: { label: 'Approuvé', tone: 'ok' },
	rejected: { label: 'Refusé', tone: 'crit' },
	expired: { label: 'Expiré', tone: 'info' },
}

function payloadText(event: AuditEvent, field: string): string | null {
	const value = event.payload[field]
	return typeof value === 'string' && value.trim() !== '' ? value : null
}

/** La décision humaine portée par l'événement : demande d'approbation ou verdict. */
export function eventDecision(event: AuditEvent): EventDecision | null {
	if (event.type === 'approval.requested')
		return { label: 'Humain requis', tone: 'warn' }
	if (event.type === 'approval.decided')
		return APPROVAL_DECISIONS[payloadText(event, 'status') ?? ''] ?? null
	return null
}

/** Le coût de l'événement en micro-dollars, quand il en porte un. */
export function eventCost(event: AuditEvent): number | null {
	const value = event.payload.cost_micros
	return typeof value === 'number' && Number.isFinite(value) ? value : null
}

/** Ce sur quoi porte l'action : outil, dépôt, sinon la tâche ou l'exécution. */
export function eventResource(event: AuditEvent): string | null {
	const named =
		payloadText(event, 'tool') ??
		payloadText(event, 'repository') ??
		payloadText(event, 'resource')
	if (named) return named
	if (event.card_id) return `tâche ${event.card_id.slice(0, 8)}`
	if (event.run_id) return `run ${event.run_id.slice(0, 8)}`
	return null
}

/** Le motif d'un refus, d'une pause ou d'un échec. */
export function eventReason(event: AuditEvent): string | null {
	return (
		payloadText(event, 'reason') ??
		payloadText(event, 'failure') ??
		payloadText(event, 'decision_note')
	)
}

/** Le membre pour qui l'agent agit (`act`), quand l'événement le nomme. */
export function eventActsFor(event: AuditEvent): string | null {
	return payloadText(event, 'initiated_by')
}

export function subjectOf(actor: AuditEvent['actor']): string {
	if (actor.kind === 'system') return 'system'
	const prefix = actor.kind === 'agent' ? 'agent' : 'user'
	return `${prefix}:${actor.id ?? actor.name}`
}

const dayKey = (date: Date) =>
	`${date.getFullYear()}-${date.getMonth()}-${date.getDate()}`

/** L'heure le jour même, « hier » la veille, sinon la date courte. */
export function eventWhen(iso: string, now: Date = new Date()): string {
	const date = new Date(iso)
	if (Number.isNaN(date.getTime())) return ''
	if (dayKey(date) === dayKey(now)) return formatTime(date)
	const yesterday = new Date(now)
	yesterday.setDate(now.getDate() - 1)
	if (dayKey(date) === dayKey(yesterday)) return 'hier'
	return formatDay(date)
}
