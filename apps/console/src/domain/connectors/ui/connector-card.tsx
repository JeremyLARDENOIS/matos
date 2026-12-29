import type { Schemas } from '#/api/api.client'
import { Button } from '#/components/ui/button'
import { Sev } from '#/domain/audit/ui/sev'
import { connectorState, expiryLabel, hostOf } from '#/domain/connectors/model'
import { cn } from '#/lib/utils'

export type ToolsState =
	| { kind: 'ok'; tools: ReadonlyArray<Schemas.McpToolResponse> }
	| { kind: 'error'; message: string }

interface Props {
	connector: Schemas.McpConnectorResponse
	busy: boolean
	tools: ToolsState | undefined
	onConnect: (id: string) => void
	onDisconnect: (id: string) => void
	onTest: (id: string) => void
	onArchive: (id: string, archived: boolean) => void
}

const STATE = {
	connected: {
		label: 'Connecté',
		ink: 'text-signal-success',
		dot: 'bg-signal-success',
	},
	expired: {
		label: 'Jeton expiré',
		ink: 'text-signal-attention-ink',
		dot: 'bg-signal-attention',
	},
	disconnected: {
		label: 'Non connecté',
		ink: 'text-muted-foreground',
		dot: 'bg-faint',
	},
	archived: { label: 'Archivé', ink: 'text-muted-foreground', dot: 'bg-faint' },
} as const

const CTA = 'squircle h-[30px] rounded-sm px-2.5 text-[12.5px]'

export function ConnectorCard({
	connector,
	busy,
	tools,
	onConnect,
	onDisconnect,
	onTest,
	onArchive,
}: Props) {
	const kind = connectorState(connector)
	const state = STATE[kind]
	const expiry = connector.connected ? expiryLabel(connector.expires_at) : null
	return (
		<article
			className={cn(
				'squircle flex min-w-0 flex-col gap-3 rounded-xl border bg-card p-4',
				kind === 'archived' && 'opacity-70',
			)}
		>
			<div className="flex items-center gap-3">
				<span
					aria-hidden="true"
					className="squircle grid size-10 shrink-0 place-items-center rounded-lg bg-action text-[16px] font-bold text-action-foreground"
				>
					{connector.name.charAt(0).toUpperCase()}
				</span>
				<div className="min-w-0 flex-1">
					<h3 className="m-0 text-[15px] font-semibold">{connector.name}</h3>
					<p className="m-0 mt-0.5 truncate text-[12.5px] text-muted-foreground">
						OAuth ·{' '}
						<span className="font-mono text-[12px]">
							{hostOf(connector.url)}
						</span>
					</p>
				</div>
				<span
					className={cn(
						'inline-flex shrink-0 items-center gap-1.5 text-[12px]',
						state.ink,
					)}
				>
					<span
						aria-hidden="true"
						className={cn('size-1.5 rounded-full', state.dot)}
					/>
					{state.label}
				</span>
			</div>
			{tools ? <ToolsResult state={tools} name={connector.name} /> : null}
			<div className="mt-auto flex flex-wrap items-center gap-2 border-t border-hairline pt-3 text-[12.5px] text-muted-foreground">
				{expiry ? (
					<span className={cn(expiry.expired && 'text-signal-attention-ink')}>
						{expiry.text}
					</span>
				) : null}
				<div className="ml-auto flex flex-wrap gap-1.5">
					{kind === 'archived' ? (
						<Button
							variant="secondary"
							className={CTA}
							disabled={busy}
							onClick={() => onArchive(connector.id, false)}
						>
							Restaurer
						</Button>
					) : (
						<>
							<Button
								variant="ghost"
								className={CTA}
								disabled={busy}
								onClick={() => onArchive(connector.id, true)}
							>
								Archiver
							</Button>
							{kind === 'disconnected' ? null : (
								<Button
									variant="ghost"
									className={CTA}
									disabled={busy}
									onClick={() => onDisconnect(connector.id)}
								>
									Se déconnecter
								</Button>
							)}
							{kind === 'connected' ? (
								<Button
									variant="secondary"
									className={CTA}
									disabled={busy}
									onClick={() => onTest(connector.id)}
								>
									Tester
								</Button>
							) : (
								<Button
									variant={kind === 'expired' ? 'default' : 'secondary'}
									className={CTA}
									disabled={busy}
									onClick={() => onConnect(connector.id)}
								>
									{kind === 'expired' ? 'Reconnecter' : 'Se connecter'}
								</Button>
							)}
						</>
					)}
				</div>
			</div>
		</article>
	)
}

function ToolsResult({ state, name }: { state: ToolsState; name: string }) {
	if (state.kind === 'error')
		return (
			<p role="alert" className="m-0 text-[13px] text-signal-danger">
				{state.message}
			</p>
		)
	return (
		<div className="text-[13px]">
			<p className="m-0 mb-1.5 text-foreground/80">
				{state.tools.length} outil{state.tools.length > 1 ? 's' : ''} exposé
				{state.tools.length > 1 ? 's' : ''} par {name}
			</p>
			{state.tools.length === 0 ? (
				<span className="text-muted-foreground">Aucun outil</span>
			) : (
				<ul className="m-0 flex list-none flex-col gap-1 p-0">
					{state.tools.map((tool) => (
						<li key={tool.name} className="flex items-center gap-2">
							<span className="min-w-0 flex-1 truncate font-mono text-[11.5px]">
								{tool.name}
							</span>
							<Sev tone={tool.read_only ? 'ok' : 'warn'}>
								{tool.read_only ? 'lecture' : 'écriture'}
							</Sev>
						</li>
					))}
				</ul>
			)}
		</div>
	)
}
