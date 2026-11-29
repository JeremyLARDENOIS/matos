import { Link } from '@tanstack/react-router'
import type { ReactNode } from 'react'
import { relativeAge } from '#/domain/dashboard/format'
import { PRIORITY_LABEL, type Task } from '#/domain/tasks/model'
import { taskPathId } from '#/domain/tasks/task-ids'

interface Props {
	task: Task
	/** Qui a créé la tâche, en toutes lettres. */
	author: string
	subtasks: ReadonlyArray<Task>
}

function Item({ label, children }: { label: string; children: ReactNode }) {
	return (
		<span className="flex min-w-0 items-center gap-1.5">
			<span className="text-faint">{label}</span>
			<span className="min-w-0 [overflow-wrap:anywhere]">{children}</span>
		</span>
	)
}

const LINK = 'text-primary'

const dayFormat = new Intl.DateTimeFormat('fr-FR', {
	day: 'numeric',
	month: 'short',
	year: 'numeric',
})
const timeFormat = new Intl.DateTimeFormat('fr-FR', {
	hour: '2-digit',
	minute: '2-digit',
})
const fullFormat = new Intl.DateTimeFormat('fr-FR', {
	dateStyle: 'full',
	timeStyle: 'medium',
})

const dayAndTime = (time: number): string =>
	`${dayFormat.format(time)} à ${timeFormat.format(time)}`

/**
 * Les propriétés d'une tâche, sur quelques lignes sous le titre. Ce qui est
 * vide n'apparaît pas ; la date exacte est dans l'infobulle.
 */
export function TaskMeta({ task, author, subtasks }: Props) {
	const card = task.card
	return (
		<fieldset
			aria-label="Propriétés"
			className="m-0 flex min-w-0 flex-wrap items-center gap-x-4 gap-y-1 border-0 p-0 pl-[30px] text-[13px] text-muted-foreground"
		>
			<Item label="Priorité">{PRIORITY_LABEL[card.priority]}</Item>
			{task.project ? <Item label="Projet">{task.project}</Item> : null}
			{card.client ? <Item label="Client">{card.client.name}</Item> : null}
			{card.labels.length ? (
				<Item label="Étiquettes">{card.labels.join(', ')}</Item>
			) : null}
			{task.parentId ? (
				<Item label="Parent">
					<Link
						to="/tasks/$taskId"
						params={{ taskId: taskPathId(task.parentId) }}
						className={LINK}
					>
						{task.parentId.slice(0, 8)}
					</Link>
				</Item>
			) : null}
			{subtasks.length ? (
				<Item label="Sous-tâches">
					<span className="flex flex-wrap gap-x-1">
						{subtasks.map((c) => (
							<Link
								key={c.id}
								to="/tasks/$taskId"
								params={{ taskId: taskPathId(c.id) }}
								className={LINK}
							>
								{c.shortId}
							</Link>
						))}
					</span>
				</Item>
			) : null}
			<span className="text-faint">
				Créée le{' '}
				<time
					dateTime={card.created_at}
					title={fullFormat.format(Date.parse(card.created_at))}
				>
					{dayAndTime(Date.parse(card.created_at))}
				</time>{' '}
				par {author}
				<span aria-hidden="true"> · </span>
				Mise à jour{' '}
				<time
					dateTime={card.updated_at}
					title={fullFormat.format(Date.parse(card.updated_at))}
				>
					{relativeAge(card.updated_at)}
				</time>
			</span>
		</fieldset>
	)
}
