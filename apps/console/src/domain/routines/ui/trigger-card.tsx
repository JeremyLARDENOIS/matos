import type { ReactNode } from 'react'
import { SectionCard } from '#/components/layout/section-card'
import { Button } from '#/components/ui/button'
import {
	githubEventLabel,
	githubText,
	repositoriesText,
	takesPullRequestFilters,
} from '#/domain/routines/github'
import {
	formatDateTime,
	relativeTime,
	type Trigger,
} from '#/domain/routines/model'
import { scheduleText } from '#/domain/routines/schedule'
import { GithubSetupHelp } from '#/domain/routines/ui/github-setup-help'
import { Kv, Sev, Sw } from '#/domain/sources/ui/kit'
import { formatDateTimeSeconds } from '#/lib/format'

interface Props {
	trigger: Trigger
	routineActive: boolean
	busy: boolean
	now: number
	/** URL du webhook de l'App, affichée dans l'aide d'un déclencheur GitHub. */
	githubWebhookUrl: string
	/** Éditeur du planning ou du déclencheur GitHub, à la place du résumé. */
	editor?: ReactNode
	onToggle: (enabled: boolean) => void
	onEdit: () => void
	onRotate: () => void
	onRemove: () => void
}

function NextRun({
	trigger,
	routineActive,
	now,
}: {
	trigger: Trigger
	routineActive: boolean
	now: number
}) {
	if (!routineActive) return <>Routine en pause ou archivée</>
	if (!trigger.enabled) return <>Déclencheur en pause</>
	if (!trigger.next_run_at) return <>Aucun passage prévu</>
	return (
		<time
			dateTime={trigger.next_run_at}
			title={formatDateTimeSeconds(trigger.next_run_at)}
		>
			{`${formatDateTime(trigger.next_run_at)} (${relativeTime(trigger.next_run_at, now)})`}
		</time>
	)
}

const TITLES: Record<Trigger['kind'], string> = {
	planning: 'Planning',
	webhook: 'Webhook',
	github: 'GitHub',
}

function GithubSummary({ trigger }: { trigger: Trigger }) {
	const github = trigger.github
	if (!github) return null
	return (
		<>
			<Kv label="Événement">
				{githubEventLabel(github.event)}
				{github.label ? ` · label « ${github.label} »` : ''}
				{github.event === 'mention' && github.command
					? ` · ${github.command}`
					: ''}
			</Kv>
			<Kv label="Dépôts">
				<span className="[overflow-wrap:anywhere]">
					{repositoriesText(github)}
				</span>
			</Kv>
			{takesPullRequestFilters(github.event) ? (
				<Kv label="Pull requests">
					{github.base_branch
						? `Vers ${github.base_branch}`
						: 'Toutes les branches'}
					{github.skip_drafts === false
						? ', brouillons compris'
						: ', sans les brouillons'}
				</Kv>
			) : null}
			<Kv label="Réponse">
				{github.reply === false
					? 'Aucun commentaire sur GitHub'
					: "Commente l'issue ou la PR à la fin du passage"}
			</Kv>
		</>
	)
}

export function TriggerCard({
	trigger,
	routineActive,
	busy,
	now,
	githubWebhookUrl,
	editor,
	onToggle,
	onEdit,
	onRotate,
	onRemove,
}: Props) {
	const planning = trigger.kind === 'planning'
	const github = trigger.kind === 'github'
	const editable = planning || github
	const title = TITLES[trigger.kind]
	return (
		<SectionCard
			title={title}
			flush
			actions={
				<>
					{planning && trigger.schedule ? (
						<Sev tone="info">{scheduleText(trigger.schedule)}</Sev>
					) : null}
					{github && trigger.github ? (
						<Sev tone="info">{githubText(trigger.github)}</Sev>
					) : null}
					<Sw
						aria-label={
							github
								? 'Activer le déclencheur GitHub'
								: `Activer le ${title.toLowerCase()}`
						}
						checked={trigger.enabled}
						disabled={busy}
						onCheckedChange={onToggle}
					/>
				</>
			}
		>
			{editor ?? (
				<>
					{github ? (
						<>
							<GithubSummary trigger={trigger} />
							<GithubSetupHelp webhookUrl={githubWebhookUrl} />
						</>
					) : planning ? (
						<Kv label="Prochain passage">
							<NextRun
								trigger={trigger}
								routineActive={routineActive}
								now={now}
							/>
						</Kv>
					) : (
						<>
							<Kv label="URL">
								<span className="text-muted-foreground">
									Affichée une seule fois, à la création ou après régénération
									du token.
								</span>
							</Kv>
							<Kv label="Token">
								<span className="font-mono text-[11.5px]">
									{trigger.token_hint
										? `••••••••${trigger.token_hint}`
										: '••••••••'}
								</span>
							</Kv>
							<Kv label="Appel">
								<span className="text-muted-foreground">
									Un POST sur l'URL lance un passage, selon la règle « si la
									tâche précédente est encore ouverte ». Le corps est ignoré.
								</span>
							</Kv>
						</>
					)}
					<div className="flex flex-wrap justify-end gap-2 border-t px-3 py-2">
						{editable ? (
							<Button
								type="button"
								size="sm"
								variant="outline"
								disabled={busy}
								onClick={onEdit}
							>
								Modifier
							</Button>
						) : (
							<Button
								type="button"
								size="sm"
								variant="outline"
								disabled={busy}
								onClick={onRotate}
							>
								Régénérer le token
							</Button>
						)}
						<Button
							type="button"
							size="sm"
							variant="outline"
							disabled={busy}
							onClick={onRemove}
						>
							Retirer
						</Button>
					</div>
				</>
			)}
		</SectionCard>
	)
}
