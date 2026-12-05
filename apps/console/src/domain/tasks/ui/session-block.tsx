import { GitMerge, RotateCcw, ScanEye } from 'lucide-react'
import type { ReactNode } from 'react'
import { Button } from '#/components/ui/button'
import {
	cliLabel,
	integrationLabel,
	objectionLabel,
	type RunnerSession,
	reviewGoing,
	reviewLabel,
	sessionStatusLabel,
} from '#/domain/runners/runner-model'

interface Props {
	session: RunnerSession
	agentName: string
	/** Un tour est en cours : la session ne peut être ni close ni intégrée. */
	locked: boolean
	busy: boolean
	onStartOver: () => void
	integrating: boolean
	onIntegrate: () => void
	reviewing: boolean
	onReview: () => void
}

function Item({ label, children }: { label: string; children: ReactNode }) {
	return (
		<span className="flex min-w-0 items-center gap-1.5">
			<span className="text-faint">{label}</span>
			<span className="min-w-0 [overflow-wrap:anywhere]">{children}</span>
		</span>
	)
}

/**
 * La session de la tâche sur un runner : où l'agent travaille, avec quel
 * CLI, sur quelle branche ; et l'action pour repartir de zéro.
 */
export function SessionBlock({
	session,
	agentName,
	locked,
	busy,
	onStartOver,
	integrating,
	onIntegrate,
	reviewing,
	onReview,
}: Props) {
	const integration = session.integration
	const status = integrationLabel(integration)
	const waiting = integration.pending || integrating
	const review = session.review
	const reviewStatus = reviewLabel(review)
	const reviewBusy = reviewGoing(review) || reviewing
	const last = review.last
	const objections = last?.objections ?? []
	return (
		<section
			aria-label="Session"
			className="ml-[30px] flex min-w-0 flex-wrap items-center gap-x-4 gap-y-1 rounded-md border bg-card px-3 py-1.5 text-[13px] text-muted-foreground"
		>
			<Item label="Session">{sessionStatusLabel(session.status)}</Item>
			<Item label="Agent">{agentName}</Item>
			<Item label="Runner">
				<span className="font-mono text-[12px]">{session.runner_id}</span>
			</Item>
			<Item label="CLI">{cliLabel(session.harness)}</Item>
			<Item label="Branche">
				<span className="font-mono text-[12px]">{session.branch}</span>
			</Item>
			{status && (
				<Item label="Intégration">
					<span title={integration.reason ?? undefined}>{status}</span>
					{integration.url && (
						<>
							{' '}
							<a
								href={integration.url}
								target="_blank"
								rel="noreferrer"
								className="text-primary underline-offset-2 hover:underline"
							>
								Voir la pull request
							</a>
						</>
					)}
				</Item>
			)}
			{reviewStatus && (
				<Item label="Relecture">
					<span title={review.reason ?? undefined}>{reviewStatus}</span>
					{last && (
						<span className="text-faint">
							{' '}
							par {cliLabel(last.harness)}
							{last.reduced_independence && ' (indépendance réduite)'}
						</span>
					)}
				</Item>
			)}
			<Button
				type="button"
				variant="outline"
				size="sm"
				className="ml-auto"
				disabled={locked || reviewBusy}
				title={
					locked
						? 'Un tour est en cours : attends sa fin pour relire'
						: reviewBusy
							? 'Une relecture est déjà en cours'
							: 'Faire relire le travail commité par un autre agent'
				}
				onClick={onReview}
			>
				<ScanEye aria-hidden="true" />
				Relire
			</Button>
			<Button
				type="button"
				variant="outline"
				size="sm"
				disabled={locked || waiting}
				title={
					locked
						? 'Un tour est en cours : attends sa fin pour intégrer'
						: waiting
							? 'Une intégration attend la réponse du runner'
							: 'Intégrer la branche : pull request ou push direct'
				}
				onClick={onIntegrate}
			>
				<GitMerge aria-hidden="true" />
				Intégrer
			</Button>
			<Button
				type="button"
				variant="outline"
				size="sm"
				disabled={locked || busy}
				title={
					locked
						? "Un tour est en cours : interromps-le d'abord"
						: 'Clore la session : le prochain tour repart avec une copie et une branche neuves'
				}
				onClick={onStartOver}
			>
				<RotateCcw aria-hidden="true" />
				Repartir de zéro
			</Button>
			{objections.length > 0 && (
				<ul
					aria-label="Objections du relecteur"
					className="basis-full list-disc space-y-0.5 pl-5 text-[12px]"
				>
					{objections.map((objection) => (
						<li
							key={`${objection.file ?? ''}:${objection.line ?? ''}:${objection.text}`}
							className="[overflow-wrap:anywhere]"
						>
							{objectionLabel(objection)}
						</li>
					))}
				</ul>
			)}
		</section>
	)
}
