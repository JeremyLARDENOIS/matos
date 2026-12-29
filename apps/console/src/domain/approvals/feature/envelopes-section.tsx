import { ShieldCheck } from 'lucide-react'
import { useState } from 'react'
import { EmptyState } from '#/components/layout/empty-state'
import { InlineAlert } from '#/components/layout/inline-alert'
import { SectionTitle } from '#/components/layout/section-title'
import { Button } from '#/components/ui/button'
import { useTeamAgents } from '#/domain/agent-team/hooks/use-team-agents'
import {
	useEnvelopes,
	useRevokeEnvelope,
} from '#/domain/approvals/hooks/use-approvals'
import {
	describeRevokeError,
	ENVELOPE_STATUS_LABEL,
	ENVELOPE_STATUS_TONE,
	type Envelope,
	formatWhen,
} from '#/domain/approvals/model'
import { Pill } from '#/domain/audit/ui/pill'
import { ConfirmDialog } from '#/domain/routines/ui/confirm-dialog'
import { shortName } from '#/lib/agent-name'

interface Props {
	notice: string | null
}

export function EnvelopesSection({ notice }: Props) {
	const [inactive, setInactive] = useState(false)
	const [target, setTarget] = useState<Envelope | null>(null)
	const [error, setError] = useState<string | null>(null)
	const query = useEnvelopes(inactive)
	const agents = useTeamAgents(false).data?.items
	const revoke = useRevokeEnvelope()
	const items = query.data?.items ?? []

	const agentName = (id: string) => {
		const agent = agents?.find((a) => a.id === id)
		return agent ? shortName(agent.name) : 'Agent inconnu'
	}

	return (
		<section aria-labelledby="envelopes-title">
			<SectionTitle
				id="envelopes-title"
				title="Pré-approbations"
				description="Appels d'outils autorisés d'avance, dans une limite d'appels et de durée."
				actions={
					<label className="flex items-center gap-1.5 text-[13px] text-muted-foreground">
						<input
							type="checkbox"
							checked={inactive}
							onChange={(event) => setInactive(event.target.checked)}
							className="size-4 accent-primary"
						/>
						Afficher les inactives
					</label>
				}
			/>
			{notice ? (
				<InlineAlert tone="info" className="mb-2">
					{notice}
				</InlineAlert>
			) : null}
			{error ? (
				<InlineAlert tone="danger" className="mb-2">
					{error}
				</InlineAlert>
			) : null}
			{query.isError ? (
				<div className="grid gap-2">
					<InlineAlert tone="danger">
						Impossible de charger les pré-approbations.
					</InlineAlert>
					<div>
						<Button variant="outline" onClick={() => void query.refetch()}>
							Réessayer
						</Button>
					</div>
				</div>
			) : query.isPending ? (
				<output className="block py-4 text-[14px] text-muted-foreground">
					Chargement des pré-approbations…
				</output>
			) : items.length === 0 ? (
				<EmptyState
					icon={ShieldCheck}
					title={
						inactive
							? 'Aucune pré-approbation'
							: 'Aucune pré-approbation active'
					}
					description="Depuis une demande d'appel d'outil, « Approuver et autoriser les prochains appels » en crée une."
					className="py-8"
				/>
			) : (
				<ul className="m-0 list-none border-t p-0">
					{items.map((envelope) => (
						<li
							key={envelope.id}
							aria-label={`Pré-approbation ${envelope.id}`}
							className="flex flex-wrap items-center gap-x-3.5 gap-y-1.5 border-b px-1 py-3"
						>
							<Pill
								tone={ENVELOPE_STATUS_TONE[envelope.status]}
								className="w-[76px]"
							>
								{ENVELOPE_STATUS_LABEL[envelope.status]}
							</Pill>
							<span className="min-w-0 flex-[1_1_320px]">
								<span className="block text-[14px]">
									{agentName(envelope.agent_id)} ·{' '}
									<span className="font-mono text-[13px]">
										{envelope.tools.join(', ')}
									</span>
								</span>
								<span className="block text-[12.5px] text-muted-foreground">
									{envelope.used_calls}/{envelope.max_calls} appels · expire le{' '}
									{formatWhen(envelope.expires_at)}
								</span>
							</span>
							{envelope.status === 'active' ? (
								<Button
									type="button"
									size="sm"
									variant="outline"
									disabled={revoke.isPending}
									aria-label={`Révoquer la pré-approbation de ${agentName(envelope.agent_id)} : ${envelope.tools.join(', ')}`}
									onClick={() => setTarget(envelope)}
								>
									Révoquer
								</Button>
							) : null}
						</li>
					))}
				</ul>
			)}
			<ConfirmDialog
				open={target !== null}
				title="Révoquer cette pré-approbation ?"
				description={
					target
						? `${agentName(target.agent_id)} devra de nouveau demander une validation pour ${target.tools.join(', ')}.`
						: ''
				}
				confirmLabel="Révoquer"
				onOpenChange={(open) => {
					if (!open) setTarget(null)
				}}
				onConfirm={() => {
					if (!target) return
					setError(null)
					revoke.mutate(
						{ path: { envelope_id: target.id } },
						{ onError: (e) => setError(describeRevokeError(e)) },
					)
					setTarget(null)
				}}
			/>
		</section>
	)
}
