import { Link } from '@tanstack/react-router'
import { subjectUrl } from '#/domain/routines/github'
import {
	ORIGIN_LABEL,
	type RoutineRun,
	relativeTime,
	runDuration,
} from '#/domain/routines/model'
import { RunBadge } from '#/domain/routines/ui/run-badge'
import { Tbl, Td, Th, Tr } from '#/domain/sources/ui/kit'
import { shortTaskId, taskPathId } from '#/domain/tasks/task-ids'
import { formatDateTimeSeconds } from '#/lib/format'

interface Props {
	runs: ReadonlyArray<RoutineRun>
	now: number
}

function Subject({ subject }: { subject: string }) {
	const url = subjectUrl(subject)
	const className = 'block font-mono text-[11.5px] [overflow-wrap:anywhere]'
	return url ? (
		<a
			href={url}
			target="_blank"
			rel="noreferrer"
			className={`${className} text-primary-ink`}
		>
			{subject}
		</a>
	) : (
		<span className={`${className} text-muted-foreground`}>{subject}</span>
	)
}

export function RunsTable({ runs, now }: Props) {
	return (
		<Tbl>
			<thead>
				<tr>
					<Th>Prévu</Th>
					<Th>Origine</Th>
					<Th>Statut</Th>
					<Th>Durée</Th>
					<Th>Tâche</Th>
					<Th>Détail</Th>
				</tr>
			</thead>
			<tbody>
				{runs.map((run) => (
					<Tr key={run.id}>
						<Td className="whitespace-nowrap text-muted-foreground">
							<time
								dateTime={run.scheduled_for}
								title={formatDateTimeSeconds(run.scheduled_for)}
							>
								{relativeTime(run.scheduled_for, now)}
							</time>
						</Td>
						<Td>
							{ORIGIN_LABEL[run.origin]}
							{run.subject ? <Subject subject={run.subject} /> : null}
						</Td>
						<Td>
							<RunBadge run={run} />
						</Td>
						<Td className="whitespace-nowrap text-muted-foreground">
							{runDuration(run)}
						</Td>
						<Td>
							{run.card_id ? (
								<Link
									to="/tasks/$taskId"
									params={{ taskId: taskPathId(run.card_id) }}
									className="font-mono text-[12px] text-primary-ink"
								>
									{shortTaskId(run.card_id)}
								</Link>
							) : (
								<span className="text-muted-foreground">—</span>
							)}
						</Td>
						<Td className="max-w-80 text-[12px] [overflow-wrap:anywhere] text-muted-foreground">
							{run.reason ?? ''}
						</Td>
					</Tr>
				))}
			</tbody>
		</Tbl>
	)
}
