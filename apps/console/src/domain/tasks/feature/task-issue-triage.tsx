import { Link } from '@tanstack/react-router'
import { ExternalLink } from 'lucide-react'
import { InlineAlert } from '#/components/layout/inline-alert'
import { Badge } from '#/components/ui/badge'
import { Button } from '#/components/ui/button'
import { useApprovals } from '#/domain/approvals/hooks/use-approvals'
import { useRunTimeline } from '#/domain/tasks/hooks/use-agent-run'
import {
	ALREADY_IMPORTED_MESSAGE,
	contextBanner,
	hasTriageToShow,
	isAlreadyImported,
	issueContextOf,
	launchBlockReason,
	MISSING_PERMISSION_MESSAGE,
	repositoryOf,
	type TriageRow,
	triageOf,
	triageRows,
	UNREACHABLE_MESSAGE,
} from '#/domain/tasks/issue-triage'
import { taskPathId } from '#/domain/tasks/task-ids'
import { useLaunchWorksites } from '#/domain/worksites/hooks/use-worksites'
import { launchErrorMessage } from '#/domain/worksites/worksite-errors'

interface Props {
	cardId: string
	runId: string | null
	runSettled: boolean
	projectId: string | null
	cardRepositories: ReadonlyArray<string>
}

interface RowProps {
	row: TriageRow
	projectId: string | null
	repository: string | null
}

function LaunchControl({ row, projectId, repository }: RowProps) {
	const launch = useLaunchWorksites()
	const blocked = launchBlockReason(projectId, repository)
	const created = launch.data?.worksites[0]?.card.id
	if (created) {
		return (
			<p className="m-0 text-[13px]">
				Chantier lancé.{' '}
				<Link
					to="/tasks/$taskId"
					params={{ taskId: taskPathId(created) }}
					className="text-primary-ink"
				>
					Ouvrir la tâche
				</Link>
			</p>
		)
	}
	const failure = launch.error
		? isAlreadyImported(launch.error)
			? ALREADY_IMPORTED_MESSAGE
			: (launchErrorMessage(launch.error) ?? null)
		: null
	return (
		<div className="grid justify-items-start gap-1">
			<Button
				type="button"
				variant="outline"
				size="sm"
				disabled={blocked !== null || launch.isPending}
				onClick={() => {
					if (!projectId || !repository) return
					launch.mutate({
						path: { project_id: projectId },
						body: { repository, prompts: [], issues: [row.issue] },
					})
				}}
			>
				{launch.isPending ? 'Lancement…' : 'Lancer le chantier'}
			</Button>
			{blocked ? (
				<span className="text-[12.5px] text-muted-foreground">{blocked}</span>
			) : null}
			{failure ? (
				<p role="alert" className="m-0 text-[13px] text-destructive">
					{failure}
				</p>
			) : null}
		</div>
	)
}

function Row({ row, projectId, repository }: RowProps) {
	return (
		<li className="grid grid-cols-[28px_minmax(0,1fr)] gap-x-3 gap-y-1.5 rounded-lg border bg-card px-3 py-2.5">
			<span className="font-mono text-[13px] text-muted-foreground">
				{row.rank}
			</span>
			<div className="grid min-w-0 gap-1.5">
				<div className="flex items-center gap-2">
					<a
						href={row.url}
						target="_blank"
						rel="noreferrer"
						className="inline-flex min-w-0 items-center gap-1 font-medium text-foreground underline underline-offset-2"
					>
						#{row.issue} {row.title}
						<ExternalLink aria-hidden="true" className="size-3 shrink-0" />
					</a>
					<Badge variant="secondary" aria-label={`Taille ${row.size}`}>
						{row.size}
					</Badge>
				</div>
				<p className="m-0 text-[13px] text-muted-foreground">{row.reason}</p>
				{row.dependsOn ? (
					<p className="m-0 text-[13px] text-muted-foreground">
						{row.dependsOn}
					</p>
				) : null}
				{row.questions.length > 0 ? (
					<div className="text-[13px]">
						<b className="font-semibold">Questions ouvertes</b>
						<ul className="m-0 list-disc pl-5">
							{row.questions.map((question) => (
								<li key={question}>{question}</li>
							))}
						</ul>
					</div>
				) : null}
				{row.action === 'plan' ? (
					<span className="text-[13px] font-medium">Plan proposé</span>
				) : (
					<LaunchControl
						row={row}
						projectId={projectId}
						repository={repository}
					/>
				)}
			</div>
		</li>
	)
}

export function TaskIssueTriage({
	cardId,
	runId,
	runSettled,
	projectId,
	cardRepositories,
}: Props) {
	const timeline = useRunTimeline(runId, runSettled)
	const approvals = useApprovals('pending')
	const steps = timeline.data?.steps ?? []
	const banner = contextBanner(issueContextOf(steps))
	const triage = triageOf(steps)
	const planProposed = (approvals.data?.items ?? []).some(
		(approval) =>
			approval.card_id === cardId && approval.kind === 'repository_change',
	)
	const repository = repositoryOf(timeline.data?.run, cardRepositories)

	return (
		<>
			{banner === 'missing_permission' ? (
				<InlineAlert tone="info">
					{MISSING_PERMISSION_MESSAGE}{' '}
					<Link to="/settings/integrations/github" className="underline">
						Ouvrir les intégrations GitHub
					</Link>
				</InlineAlert>
			) : null}
			{banner === 'unreachable' ? (
				<InlineAlert tone="info">{UNREACHABLE_MESSAGE}</InlineAlert>
			) : null}
			{hasTriageToShow(triage) ? (
				<section aria-label="Tri des issues" className="grid gap-2">
					<h2 className="m-0 text-[14px] font-semibold">Tri des issues</h2>
					<ol className="m-0 grid list-none gap-2 p-0">
						{triageRows(triage.entries, planProposed).map((row) => (
							<Row
								key={row.issue}
								row={row}
								projectId={projectId}
								repository={repository}
							/>
						))}
					</ol>
					{triage.refused.length > 0 ? (
						<div className="text-[13px]">
							<b className="font-semibold">Lignes refusées</b>
							<ul className="m-0 list-disc pl-5 text-muted-foreground">
								{triage.refused.map((line) => (
									<li key={line}>{line}</li>
								))}
							</ul>
						</div>
					) : null}
				</section>
			) : null}
		</>
	)
}
