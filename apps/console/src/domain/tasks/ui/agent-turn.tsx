import { Check, ChevronRight, Loader2, Square, X } from 'lucide-react'
import { type ReactNode, useEffect, useState } from 'react'
import { Markdown, safeHref } from '#/components/markdown'
import type { RunStreamEvent } from '#/domain/tasks/run-stream'
import { AgentTile } from '#/domain/tasks/ui/agent-chip'
import {
	commandOf,
	documentReading,
	foldValue,
	formatElapsed,
	groupTools,
	type PageReading,
	pageReading,
	type SubAgent,
	subAgentOf,
	subAgentReport,
	type ToolBlock,
	type ToolStatus,
	type TurnItem,
	toolKind,
	toolsSummary,
	turnBlocks,
} from '#/domain/tasks/ui/agent-turn-model'
import {
	type ShellTokenKind,
	tokenizeShell,
} from '#/domain/tasks/ui/shell-tokens'
import { cn } from '#/lib/utils'

const STATUS_LABEL: Record<ToolStatus, string> = {
	pending: 'En cours',
	ok: 'Réussi',
	failed: 'Échec',
}

const STOP_SHORTCUT = 'Control+. Meta+.'

export function StopButton({
	cancelling,
	onStop,
	showLabel = false,
}: {
	cancelling: boolean
	onStop: () => void
	showLabel?: boolean
}) {
	const label = cancelling ? 'Arrêt en cours…' : 'Arrêter'
	return (
		<button
			type="button"
			aria-label={label}
			aria-keyshortcuts={STOP_SHORTCUT}
			title={`${label} (⌘ .)`}
			disabled={cancelling}
			onClick={onStop}
			className={cn(
				'inline-flex items-center gap-1.5 rounded-md border text-[13px] font-medium text-foreground hover:bg-secondary disabled:opacity-60',
				showLabel
					? 'h-7 px-2.5'
					: 'squircle size-[34px] justify-center rounded-md',
			)}
		>
			{cancelling ? (
				<Loader2 aria-hidden="true" className="size-3.5 animate-spin" />
			) : (
				<Square aria-hidden="true" className="size-3.5 fill-current" />
			)}
			{showLabel ? label : null}
		</button>
	)
}

export function TurnHeader({
	agent,
	status,
	active,
	actions,
}: {
	agent: { name: string; hue: number }
	status: string
	active: boolean
	actions?: ReactNode
}) {
	return (
		<div className="flex min-h-7 flex-wrap items-center gap-x-2 gap-y-1 text-[13px]">
			<b className="font-semibold">{agent.name}</b>
			<span aria-hidden="true" className="text-muted-foreground">
				·
			</span>
			<span className="text-muted-foreground">{status}</span>
			{active ? (
				<span className="text-[13px] text-muted-foreground">écrit…</span>
			) : null}
			{actions ? <span className="ml-auto">{actions}</span> : null}
		</div>
	)
}

const TOKEN_CLASS: Record<ShellTokenKind, string> = {
	command: 'font-semibold text-foreground',
	flag: 'text-primary',
	string: 'text-signal-success',
	variable: 'text-primary',
	operator: 'text-muted-foreground',
	comment: 'italic text-muted-foreground/70',
	text: '',
}

function ShellCommand({ source }: { source: string }) {
	let offset = 0
	return (
		<>
			{tokenizeShell(source).map((token) => {
				const key = offset
				offset += token.text.length
				return (
					<span key={key} className={TOKEN_CLASS[token.kind]}>
						{token.text}
					</span>
				)
			})}
		</>
	)
}

function FoldedValue({
	label,
	value,
	shell = false,
}: {
	label: string
	value: string
	shell?: boolean
}) {
	const [all, setAll] = useState(false)
	const { shown, folded } = foldValue(value)
	if (value === '') return null
	return (
		<div className="grid gap-1">
			<span className="text-[11.5px] font-medium text-muted-foreground">
				{label}
			</span>
			<pre className="m-0 max-h-none overflow-x-auto rounded-md border bg-secondary/50 p-2 font-mono text-[11.5px] leading-snug whitespace-pre-wrap break-words">
				{shell ? (
					<ShellCommand source={all ? value : shown} />
				) : all ? (
					value
				) : (
					shown
				)}
			</pre>
			{folded ? (
				<button
					type="button"
					onClick={() => setAll(!all)}
					className="justify-self-start rounded-md px-1.5 py-0.5 text-[12px] font-medium text-muted-foreground hover:bg-secondary hover:text-foreground"
				>
					{all ? 'Réduire' : 'Afficher tout'}
				</button>
			) : null}
		</div>
	)
}

function StatusMark({ status }: { status: ToolStatus }) {
	return (
		<span
			className="inline-flex shrink-0 items-center"
			title={STATUS_LABEL[status]}
		>
			{status === 'pending' ? (
				<Loader2
					aria-hidden="true"
					className="size-3.5 animate-spin text-muted-foreground motion-reduce:animate-none"
				/>
			) : status === 'failed' ? (
				<X
					aria-hidden="true"
					strokeWidth={3}
					className="size-3.5 text-signal-danger"
				/>
			) : (
				<Check
					aria-hidden="true"
					strokeWidth={3}
					className="size-3.5 text-signal-success"
				/>
			)}
			<span className="sr-only">{STATUS_LABEL[status]}</span>
		</span>
	)
}

const ROW =
	'flex w-full min-w-0 items-center gap-2.5 rounded-sm py-[7px] text-left text-[13px] outline-none hover:bg-tile focus-visible:outline-2 focus-visible:outline-ring'

function ToolRow({ block }: { block: ToolBlock }) {
	const [open, setOpen] = useState(false)
	const command = commandOf(block)
	const reading = documentReading(block)
	return (
		<li className="min-w-0">
			<button
				type="button"
				aria-expanded={open}
				onClick={() => setOpen(!open)}
				className={ROW}
			>
				<StatusMark status={block.status} />
				<span className="w-[84px] shrink-0 truncate text-muted-foreground">
					{reading ? 'Document' : toolKind(block.tool)}
				</span>
				{reading ? (
					<span className="min-w-0 flex-1 truncate" title={reading}>
						{reading}
					</span>
				) : (
					<span className="min-w-0 flex-1 truncate font-mono text-xs">
						{command ? <ShellCommand source={block.summary} /> : block.summary}
					</span>
				)}
				<ChevronRight
					aria-hidden="true"
					className={cn(
						'size-3.5 shrink-0 transition-transform motion-reduce:transition-none',
						open && 'rotate-90',
					)}
				/>
			</button>
			{open ? (
				<div className="mt-1 mb-2 ml-6 grid gap-2">
					{command ? (
						<>
							{command.description ? (
								<span className="text-[12px] text-muted-foreground">
									{command.description}
								</span>
							) : null}
							<FoldedValue label="Commande" value={command.command} shell />
						</>
					) : (
						<FoldedValue label="Entrée" value={block.input} />
					)}
					<FoldedValue label="Sortie" value={block.output ?? ''} />
				</div>
			) : null}
		</li>
	)
}

/** Une page web lue par l'agent : son adresse, la réponse du site, son texte. */
function PageRow({ page }: { page: PageReading }) {
	const [open, setOpen] = useState(false)
	const href = safeHref(page.url)
	return (
		<li className="min-w-0">
			<button
				type="button"
				aria-expanded={open}
				onClick={() => setOpen(!open)}
				className={ROW}
			>
				<StatusMark status={page.status} />
				<span className="shrink-0 sm:w-[84px] text-muted-foreground">Page</span>
				<span className="min-w-0 flex-1 truncate" title={page.url}>
					{page.url.replace(/^https:\/\//, '')}
				</span>
				<span className="max-w-[45%] shrink-0 truncate text-xs text-muted-foreground">
					{page.outcome}
				</span>
				<ChevronRight
					aria-hidden="true"
					className={cn(
						'size-3.5 shrink-0 transition-transform motion-reduce:transition-none',
						open && 'rotate-90',
					)}
				/>
			</button>
			{open ? (
				<div className="mt-1 mb-2 ml-6 grid gap-2">
					{href ? (
						<a
							href={href}
							target="_blank"
							rel="noopener noreferrer"
							className="justify-self-start text-[12.5px] text-primary-ink underline-offset-2 [overflow-wrap:anywhere] hover:underline"
						>
							{page.url}
						</a>
					) : null}
					{page.content ? (
						<FoldedValue label="Début du texte lu" value={page.content} />
					) : page.status === 'ok' ? (
						<span className="text-[12px] text-muted-foreground">
							Le texte de cette page n'a pas été gardé.
						</span>
					) : null}
				</div>
			) : null}
		</li>
	)
}

/** Un sous-agent : une ligne repliée « nom · tâche », ses actions dessous. */
function SubAgentReport({ source }: { source: string }) {
	if (source === '') return null
	return (
		<div className="grid gap-1">
			<span className="text-[11.5px] font-medium text-muted-foreground">
				Rapport
			</span>
			<div className="max-h-[32rem] overflow-auto rounded-md border bg-secondary/30 px-3 py-2 text-[13px]">
				<Markdown source={source} />
			</div>
		</div>
	)
}

function SubAgentRow({ block, agent }: { block: ToolBlock; agent: SubAgent }) {
	const [open, setOpen] = useState(false)
	const items = groupTools(block.children)
	return (
		<li className="min-w-0">
			<button
				type="button"
				aria-expanded={open}
				onClick={() => setOpen(!open)}
				className={ROW}
			>
				<StatusMark status={block.status} />
				<span className="w-[84px] shrink-0 truncate font-medium">
					{agent.name}
				</span>
				<span className="min-w-0 flex-1 truncate text-muted-foreground">
					{agent.task}
				</span>
				<ChevronRight
					aria-hidden="true"
					className={cn(
						'size-3.5 shrink-0 transition-transform motion-reduce:transition-none',
						open && 'rotate-90',
					)}
				/>
			</button>
			{open ? (
				<div className="mt-1 mb-2 ml-6 grid gap-2 border-l pl-3">
					<FoldedValue label="Consigne" value={agent.prompt} />
					{items.length > 0 ? (
						<ul className="m-0 grid list-none gap-1 p-0">
							{items.map((item) =>
								item.type === 'tools' ? (
									<li key={item.key} className="min-w-0">
										<ToolList tools={item.tools} />
									</li>
								) : (
									<BlockView key={item.key} item={item} active={false} />
								),
							)}
						</ul>
					) : (
						<span className="text-[12px] text-muted-foreground">
							Aucune action enregistrée.
						</span>
					)}
					<SubAgentReport source={subAgentReport(block.output)} />
				</div>
			) : null}
		</li>
	)
}

function ToolList({ tools }: { tools: ToolBlock[] }) {
	return (
		<ul className="m-0 grid list-none p-0">
			{tools.map((tool) => {
				const page = pageReading(tool)
				if (page) return <PageRow key={tool.key} page={page} />
				const agent = subAgentOf(tool)
				return agent ? (
					<SubAgentRow key={tool.key} block={tool} agent={agent} />
				) : (
					<ToolRow key={tool.key} block={tool} />
				)
			})}
		</ul>
	)
}

function ToolGroup({ tools, active }: { tools: ToolBlock[]; active: boolean }) {
	const [open, setOpen] = useState(active || tools.length <= 5)
	const [head, ...kinds] = toolsSummary(tools).split(' · ')
	return (
		<li className="squircle min-w-0 overflow-hidden rounded-xl border bg-card">
			<button
				type="button"
				aria-expanded={open}
				onClick={() => setOpen(!open)}
				className="flex min-h-11 w-full items-center gap-2.5 px-3.5 text-left text-[13px] font-medium outline-none hover:bg-tile/60 focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-ring"
			>
				<ChevronRight
					aria-hidden="true"
					className={cn(
						'size-3.5 shrink-0 text-muted-foreground transition-transform motion-reduce:transition-none',
						open && 'rotate-90',
					)}
				/>
				<span>
					{head}
					{kinds.length > 0 ? (
						<span className="font-normal text-muted-foreground">
							{` · ${kinds.join(' · ')}`}
						</span>
					) : null}
				</span>
			</button>
			{open ? (
				<div className="border-t border-hairline px-3.5 pt-1 pb-2.5">
					<ToolList tools={tools} />
				</div>
			) : null}
		</li>
	)
}

function BlockView({ item, active }: { item: TurnItem; active: boolean }) {
	if (item.type === 'text') {
		return (
			<li className="min-w-0 text-[15px] leading-[1.55]">
				<Markdown source={item.text} />
				{item.truncated ? (
					<p className="m-0 mt-1 text-[12px] text-muted-foreground">
						texte tronqué
					</p>
				) : null}
			</li>
		)
	}
	if (item.type === 'system') {
		return (
			<li className="m-0 text-[12.5px] text-muted-foreground">{item.text}</li>
		)
	}
	return <ToolGroup tools={item.tools} active={active} />
}

function WorkingIndicator({ since }: { since?: string }) {
	const start = since ? Date.parse(since) : Number.NaN
	const [now, setNow] = useState(() => Date.now())
	useEffect(() => {
		const timer = setInterval(() => setNow(Date.now()), 1000)
		return () => clearInterval(timer)
	}, [])
	return (
		<p
			aria-live="off"
			className="m-0 flex items-center gap-2 text-[13px] text-muted-foreground"
		>
			<Loader2
				aria-hidden="true"
				className="size-3.5 animate-spin motion-reduce:animate-none"
			/>
			<span>
				Travaille
				{Number.isNaN(start) ? '…' : ` depuis ${formatElapsed(now - start)}`}
			</span>
		</p>
	)
}

export function AgentTurn({
	events,
	live,
	active,
	header,
	avatar,
	since,
	flat = false,
}: {
	/** Les appels d'outils à plat, sans le repli « N actions » par groupe. */
	flat?: boolean
	events: ReadonlyArray<RunStreamEvent>
	live: string
	active: boolean
	header?: ReactNode
	avatar?: { hue: number }
	/** Le début du run : l'indicateur « Travaille depuis… » compte à partir de là. */
	since?: string
}) {
	const blocks = groupTools(turnBlocks(events))
	return (
		<section
			aria-label="Exécution de l'agent"
			aria-live="polite"
			aria-busy={active}
			className={cn(
				'grid gap-x-3.5',
				avatar ? 'grid-cols-[36px_minmax(0,1fr)]' : 'grid-cols-[minmax(0,1fr)]',
			)}
		>
			{avatar ? <AgentTile hue={avatar.hue} /> : null}
			<div className="min-w-0">
				{header}
				{blocks.length > 0 || live || active ? (
					<div className="mt-1.5 grid gap-3">
						{blocks.length > 0 ? (
							<ul className="m-0 grid list-none gap-3 p-0">
								{blocks.map((block) =>
									flat && block.type === 'tools' ? (
										<li key={block.key} className="min-w-0">
											<ToolList tools={block.tools} />
										</li>
									) : (
										<BlockView key={block.key} item={block} active={active} />
									),
								)}
							</ul>
						) : null}
						{live ? (
							<div
								aria-live="off"
								className={cn(
									'min-w-0 text-[15px] leading-[1.55]',
									active &&
										"[&_p:last-child]:after:ml-1 [&_p:last-child]:after:inline-block [&_p:last-child]:after:h-[1.1em] [&_p:last-child]:after:w-[2px] [&_p:last-child]:after:animate-pulse [&_p:last-child]:after:bg-muted-foreground [&_p:last-child]:after:align-middle [&_p:last-child]:after:content-[''] motion-reduce:[&_p:last-child]:after:animate-none",
								)}
							>
								<Markdown source={live} />
							</div>
						) : null}
						{active && !live ? <WorkingIndicator since={since} /> : null}
					</div>
				) : null}
			</div>
		</section>
	)
}
