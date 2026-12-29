import { Shield } from 'lucide-react'
import { Markdown } from '#/components/markdown'
import { Button } from '#/components/ui/button'
import {
	type Approval,
	type Decision,
	formatWhen,
	issuesOf,
	type OnApprove,
	planOf,
	prettyJson,
	toolCallOf,
} from '#/domain/approvals/model'

interface Props {
	approval: Approval
	busy: boolean
	onDecide: (id: string, decision: Decision) => void
}

const CONSEQUENCE: Record<OnApprove, string> = {
	resume_run: "Autoriser relance l'agent.",
	apply_plan:
		"Autoriser applique le plan : l'agent travaille sur une branche et ouvre une pull request en brouillon.",
	open_issues: 'Autoriser ouvre les issues sur GitHub.',
	record_only: 'Ta décision est seulement enregistrée.',
}

const MONO = 'font-mono text-[13px]'
const BOX =
	'squircle max-h-72 overflow-auto rounded-md border bg-card px-3 py-2'

function Detail({ approval }: { approval: Approval }) {
	const plan = planOf(approval)
	if (plan) {
		return (
			<>
				<p className="m-0 mt-1.5 text-[13px] text-muted-foreground">
					Sur <span className={MONO}>{plan.repository}</span> depuis la branche{' '}
					<span className={MONO}>{plan.baseBranch}</span>.
				</p>
				<section aria-label="Plan" className={`mt-2.5 ${BOX}`}>
					<Markdown source={plan.plan} variant="document" />
				</section>
				{plan.truncated ? (
					<p className="m-0 mt-1 text-xs text-muted-foreground">
						Le plan était trop long : sa fin est coupée.
					</p>
				) : null}
			</>
		)
	}
	const issues = issuesOf(approval)
	if (issues) {
		return (
			<ul className={`m-0 mt-2.5 grid list-none gap-1 text-[13px] ${BOX}`}>
				{issues.map((issue) => (
					<li key={`${issue.repository} ${issue.title}`}>
						<span className={MONO}>{issue.repository}</span> {issue.title}
					</li>
				))}
			</ul>
		)
	}
	const call = toolCallOf(approval)
	if (call) {
		return (
			<>
				<p className="m-0 mt-1.5 text-[13px] text-muted-foreground">
					Outil <span className={MONO}>{call.tool}</span>
				</p>
				<pre
					className={`m-0 mt-2 font-mono text-xs leading-[1.6] whitespace-pre-wrap break-words ${BOX}`}
				>
					{prettyJson(call.arguments)}
				</pre>
			</>
		)
	}
	return null
}

/** Une décision qu'un agent attend sur cette tâche : rien ne bouge sans elle. */
export function ConsentCard({ approval, busy, onDecide }: Props) {
	return (
		<article
			aria-label={approval.title}
			className="squircle rounded-xl border border-signal-attention/40 bg-signal-attention-soft/50 px-[18px] py-3"
		>
			<p className="m-0 flex items-center gap-2 text-[13px] font-semibold text-signal-attention-ink">
				<Shield aria-hidden="true" className="size-4" />
				Ton accord est demandé
			</p>
			<h3 className="m-0 mt-1.5 text-[15px] leading-normal font-normal">
				{approval.title}
			</h3>
			<Detail approval={approval} />
			<p className="m-0 mt-2 text-[13px] text-muted-foreground">
				{CONSEQUENCE[approval.on_approve]} Expire le{' '}
				{formatWhen(approval.expires_at)}. Ta décision sera inscrite au journal
				d'audit.
			</p>
			<div className="mt-3.5 flex flex-wrap gap-2">
				<Button
					className="squircle h-9 rounded-md px-4 text-sm"
					disabled={busy}
					aria-label={`Autoriser : ${approval.title}`}
					onClick={() => onDecide(approval.id, 'approve')}
				>
					Autoriser
				</Button>
				<Button
					variant="outline"
					className="squircle h-9 rounded-md border-border px-4 text-sm"
					disabled={busy}
					aria-label={`Refuser : ${approval.title}`}
					onClick={() => onDecide(approval.id, 'reject')}
				>
					Refuser
				</Button>
			</div>
		</article>
	)
}
