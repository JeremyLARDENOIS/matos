import { Maximize2 } from 'lucide-react'
import { Markdown } from '#/components/markdown'
import { Button } from '#/components/ui/button'
import {
	Dialog,
	DialogContent,
	DialogDescription,
	DialogHeader,
	DialogTitle,
	DialogTrigger,
} from '#/components/ui/dialog'
import {
	type Approval,
	issuesOf,
	planOf,
	prettyJson,
	toolCallOf,
} from '#/domain/approvals/model'

const PRE =
	'squircle m-0 max-h-72 overflow-auto rounded-md border bg-background p-2.5 font-mono text-[12px] leading-[1.5] whitespace-pre-wrap break-words'

export const CODE =
	'rounded-[5px] bg-secondary px-1.5 py-px font-mono text-[12px] text-foreground'

/** Ce sur quoi porte la demande, en une ligne : l'outil, le dépôt ou rien. */
export function ApprovalTarget({ approval }: { approval: Approval }) {
	const call = toolCallOf(approval)
	const plan = planOf(approval)
	if (call)
		return (
			<span>
				<span className="text-muted-foreground">Outil</span>{' '}
				<code className={CODE}>{call.tool}</code>
			</span>
		)
	if (plan)
		return (
			<span>
				<span className="text-muted-foreground">Dépôt</span>{' '}
				<code className={CODE}>{plan.repository}</code>{' '}
				<span className="text-muted-foreground">depuis</span>{' '}
				<code className={CODE}>{plan.baseBranch}</code>
			</span>
		)
	return null
}

/** Le contenu de la demande : plan, issues, arguments d'outil ou détail brut. */
export function ApprovalDetail({ approval: a }: { approval: Approval }) {
	const call = toolCallOf(a)
	const plan = planOf(a)
	const issues = issuesOf(a)
	if (plan)
		return (
			<div className="grid gap-1.5">
				<section
					aria-label="Plan"
					className="squircle max-h-96 overflow-auto rounded-md border bg-background px-3 py-2"
				>
					<Markdown source={plan.plan} variant="document" />
				</section>
				<Dialog>
					<DialogTrigger asChild>
						<Button
							type="button"
							size="sm"
							variant="outline"
							className="w-fit"
							aria-label={`Ouvrir le plan en grand : ${a.title}`}
						>
							<Maximize2 aria-hidden="true" className="size-3.5" />
							Ouvrir le plan en grand
						</Button>
					</DialogTrigger>
					<DialogContent className="h-[90vh] max-w-5xl">
						<DialogHeader>
							<DialogTitle>{a.title}</DialogTitle>
							<DialogDescription>
								{plan.repository} depuis {plan.baseBranch}
							</DialogDescription>
						</DialogHeader>
						<div className="min-h-0 flex-1 overflow-auto rounded-md border bg-background px-5 py-3">
							<Markdown source={plan.plan} variant="document" />
						</div>
					</DialogContent>
				</Dialog>
				{plan.truncated ? (
					<p className="m-0 text-xs text-muted-foreground">
						Le plan était trop long : sa fin est coupée.
					</p>
				) : null}
			</div>
		)
	if (issues)
		return (
			<section aria-label="Issues à ouvrir" className="grid gap-1.5">
				<p className="m-0 text-xs text-muted-foreground">
					Rien n'est ouvert sur GitHub avant « Ouvrir les issues ».
				</p>
				<ul className="m-0 grid list-none gap-1 p-0 text-[13px]">
					{issues.map((issue) => (
						<li key={`${issue.repository} ${issue.title}`}>
							<code className={CODE}>{issue.repository}</code> {issue.title}
						</li>
					))}
				</ul>
			</section>
		)
	if (call)
		return (
			<section aria-label="Arguments">
				<pre className={PRE}>{prettyJson(call.arguments)}</pre>
			</section>
		)
	if (Object.keys(a.detail).length > 0)
		return (
			<section aria-label="Détail">
				<pre className={PRE}>{prettyJson(a.detail)}</pre>
			</section>
		)
	return null
}
