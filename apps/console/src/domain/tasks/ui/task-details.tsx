import { Link } from '@tanstack/react-router'
import type { ReactNode } from 'react'
import type { Schemas } from '#/api/api.client'
import { PixelCrab } from '#/components/brand/pixel-crab'
import { DateInput } from '#/components/ui/date-input'
import { FormSelect } from '#/components/ui/form-select'
import {
	formatCost,
	formatTokens,
	relativeAge,
} from '#/domain/dashboard/format'
import { useMoney } from '#/domain/organization/hooks/use-money'
import { PRIORITY_LABEL, type Task } from '#/domain/tasks/model'
import { taskPathId } from '#/domain/tasks/task-ids'
import {
	type CardPatch,
	CriteriaField,
	DescriptionField,
	LabelsField,
} from '#/domain/tasks/ui/card-fields'
import { formatDateTimeFull, formatDateTimeYear } from '#/lib/format'
import { cn } from '#/lib/utils'

export interface TaskDetailsProps {
	task: Task
	agent: { name: string; hue: number; model: string } | null
	/** Qui a créé la tâche, en toutes lettres. */
	author: string
	parentShortId: string | null
	subtasks: ReadonlyArray<Task>
	/** Le début du dernier run. */
	startedAt: string | null
	/** Les compteurs du run en cours. */
	usage: { tokens: number; costMicros: number } | null
	/** Les accès de l'agent assigné. */
	grants: { repositories: number; connectors: number } | null
	pendingDecisions: number
	members: ReadonlyArray<Schemas.MemberResponse>
	clients: ReadonlyArray<Schemas.ClientResponse>
	onPatch: (patch: CardPatch) => void
}

const PRIORITIES: ReadonlyArray<Schemas.PriorityDto> = [
	'low',
	'normal',
	'high',
	'urgent',
]
const ESTIMATES: ReadonlyArray<Schemas.EstimateDto> = [
	'xs',
	's',
	'm',
	'l',
	'xl',
]
const SELECT = 'h-8 w-44 text-[13px]'

const LINK = 'text-link hover:text-foreground'
const MONO = 'font-mono text-xs'

function When({ iso, relative = false }: { iso: string; relative?: boolean }) {
	const time = Date.parse(iso)
	return (
		<time dateTime={iso} title={formatDateTimeFull(time)}>
			{relative ? relativeAge(iso) : formatDateTimeYear(time)}
		</time>
	)
}

function Row({
	label,
	mono = false,
	children,
}: {
	label: string
	mono?: boolean
	children: ReactNode
}) {
	return (
		<div className="flex justify-between gap-3 border-b border-hairline py-2.5">
			<dt className="shrink-0 text-muted-foreground">{label}</dt>
			<dd
				className={cn(
					'm-0 min-w-0 text-right [overflow-wrap:anywhere]',
					mono && MONO,
				)}
			>
				{children}
			</dd>
		</div>
	)
}

function Guard({
	attention = false,
	children,
}: {
	attention?: boolean
	children: ReactNode
}) {
	return (
		<li className="flex gap-2">
			<span
				aria-hidden="true"
				className={cn(
					'w-2.5 shrink-0 font-bold',
					attention ? 'text-signal-attention-ink' : 'text-signal-success',
				)}
			>
				{attention ? '!' : '✓'}
			</span>
			{children}
		</li>
	)
}

const plural = (n: number, one: string, many: string) =>
	`${n} ${n === 1 ? one : many}`

/** Le panneau de droite du fil : les propriétés de la tâche, puis ses garde-fous. */
export function TaskDetails({
	task,
	agent,
	author,
	parentShortId,
	subtasks,
	startedAt,
	usage,
	grants,
	pendingDecisions,
	members,
	clients,
	onPatch,
}: TaskDetailsProps) {
	const money = useMoney()
	const card = task.card
	const owner = card.assignee_subject ?? ''
	const client = card.client
	return (
		<aside
			aria-label="Détails de la tâche"
			className="min-w-0 text-[13.5px] leading-[1.4]"
		>
			<DescriptionField value={card.description} onSave={onPatch} />
			<CriteriaField criteria={card.acceptance_criteria} onSave={onPatch} />
			<h2 className="m-0 text-[13px] font-semibold text-muted-foreground">
				Détails
			</h2>
			<dl className="m-0 mt-3.5 flex flex-col">
				<Row label="Agent">
					{agent ? (
						<span className="inline-flex items-center gap-1.5">
							<PixelCrab hue={agent.hue} />
							{agent.name}
						</span>
					) : (
						<span className="text-muted-foreground">Non assignée</span>
					)}
				</Row>
				{agent?.model ? (
					<Row label="Modèle" mono>
						{agent.model}
					</Row>
				) : null}
				{task.project ? <Row label="Projet">{task.project}</Row> : null}
				<Row label="Client">
					<FormSelect
						aria-label="Client"
						className={SELECT}
						value={client?.id ?? ''}
						onChange={(event) =>
							onPatch({ client_id: event.target.value || null })
						}
					>
						<option value="">Aucun</option>
						{client && !clients.some((c) => c.id === client.id) ? (
							<option value={client.id}>{client.name}</option>
						) : null}
						{clients.map((c) => (
							<option key={c.id} value={c.id}>
								{c.name}
							</option>
						))}
					</FormSelect>
				</Row>
				{card.repositories.length > 0 ? (
					<Row label={card.repositories.length > 1 ? 'Dépôts' : 'Dépôt'} mono>
						{card.repositories.map((name) => (
							<span key={name} className="block">
								{name}
							</span>
						))}
					</Row>
				) : null}
				<Row label="Priorité">
					<FormSelect
						aria-label="Priorité"
						className={SELECT}
						value={card.priority}
						onChange={(event) =>
							onPatch({ priority: event.target.value as Schemas.PriorityDto })
						}
					>
						{PRIORITIES.map((p) => (
							<option key={p} value={p}>
								{PRIORITY_LABEL[p]}
							</option>
						))}
					</FormSelect>
				</Row>
				<Row label="Estimation">
					<FormSelect
						aria-label="Estimation"
						className={SELECT}
						value={card.estimate ?? ''}
						onChange={(event) =>
							onPatch({
								estimate: (event.target.value ||
									null) as Schemas.EstimateDto | null,
							})
						}
					>
						<option value="">Aucune</option>
						{ESTIMATES.map((e) => (
							<option key={e} value={e}>
								{e.toUpperCase()}
							</option>
						))}
					</FormSelect>
				</Row>
				<Row label="Échéance">
					<DateInput
						aria-label="Échéance"
						value={card.due_date ?? ''}
						onChange={(event) => {
							if (event.target.validity.badInput) return
							const due = event.target.value || null
							if (due !== (card.due_date ?? null)) onPatch({ due_date: due })
						}}
						wrapperClassName="w-44"
					/>
				</Row>
				<Row label="Responsable">
					<FormSelect
						aria-label="Responsable"
						className={SELECT}
						value={owner}
						onChange={(event) =>
							onPatch({ assignee_subject: event.target.value || null })
						}
					>
						<option value="">Personne</option>
						{owner && !members.some((m) => m.subject === owner) ? (
							<option value={owner}>{owner}</option>
						) : null}
						{members.map((m) => (
							<option key={m.subject} value={m.subject}>
								{m.name}
							</option>
						))}
					</FormSelect>
				</Row>
				<Row label="Étiquettes">
					<LabelsField labels={card.labels} onSave={onPatch} />
				</Row>
				<Row label="Origine">{author}</Row>
				{task.parentId ? (
					<Row label="Parent">
						<Link
							to="/tasks/$taskId"
							params={{ taskId: taskPathId(task.parentId) }}
							className={cn(LINK, MONO)}
						>
							{parentShortId ?? task.parentId.slice(0, 8)}
						</Link>
					</Row>
				) : null}
				{subtasks.length > 0 ? (
					<Row label="Sous-tâches">
						<span className="flex flex-wrap justify-end gap-x-2">
							{subtasks.map((c) => (
								<Link
									key={c.id}
									to="/tasks/$taskId"
									params={{ taskId: taskPathId(c.id) }}
									className={cn(LINK, MONO)}
								>
									{c.shortId}
								</Link>
							))}
						</span>
					</Row>
				) : null}
				{startedAt ? (
					<Row label="Démarrée">
						<When iso={startedAt} relative />
					</Row>
				) : null}
				<Row label="Créée">
					<When iso={card.created_at} />
				</Row>
				<Row label="Mise à jour">
					<When iso={card.updated_at} relative />
				</Row>
				{usage ? (
					<>
						<Row label="Jetons">{formatTokens(usage.tokens)}</Row>
						<Row label="Coût">{formatCost(usage.costMicros, money)}</Row>
					</>
				) : null}
			</dl>
			<h2 className="m-0 mt-5 text-[13px] font-semibold text-muted-foreground">
				Garde-fous
			</h2>
			<ul className="m-0 mt-3 flex list-none flex-col gap-2.5 p-0 text-[13px]">
				{grants ? (
					<>
						<Guard>
							{card.repositories.length > 0
								? `Accès limité à ${plural(card.repositories.length, 'dépôt choisi', 'dépôts choisis')} pour cette tâche`
								: grants.repositories > 0
									? `Accès limité à ${plural(grants.repositories, 'dépôt autorisé', 'dépôts autorisés')}`
									: 'Aucun dépôt accessible'}
						</Guard>
						<Guard>
							{grants.connectors > 0
								? `Accès limité à ${plural(grants.connectors, 'connecteur autorisé', 'connecteurs autorisés')}`
								: 'Aucun connecteur autorisé'}
						</Guard>
					</>
				) : (
					<Guard>Aucun agent assigné : rien ne s'exécute</Guard>
				)}
				{pendingDecisions > 0 ? (
					<Guard attention>
						{pendingDecisions === 1
							? 'Une décision attend ton accord'
							: `${pendingDecisions} décisions attendent ton accord`}
					</Guard>
				) : null}
			</ul>
			<Link
				to="/audit/{-$tab}"
				params={{ tab: 'activite' }}
				className={cn('mt-[18px] inline-block text-[13px]', LINK)}
			>
				Voir dans le journal d'audit
			</Link>
		</aside>
	)
}
