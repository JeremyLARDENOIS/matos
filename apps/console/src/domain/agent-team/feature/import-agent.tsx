import { useNavigate } from '@tanstack/react-router'
import { type ChangeEvent, useRef, useState } from 'react'
import { InlineAlert } from '#/components/layout/inline-alert'
import { Button } from '#/components/ui/button'
import {
	Dialog,
	DialogContent,
	DialogDescription,
	DialogFooter,
	DialogHeader,
	DialogTitle,
} from '#/components/ui/dialog'
import {
	BUNDLE_MAX_BYTES,
	describeImportError,
	type ReadBundle,
	readBundle,
} from '#/domain/agent-team/agent-bundle'
import {
	useImportTeamAgent,
	useTeamAgents,
} from '#/domain/agent-team/hooks/use-team-agents'
import { BundlePreview } from '#/domain/agent-team/ui/bundle-preview'

interface Props {
	className?: string
}

async function readFile(file: File): Promise<ReadBundle> {
	if (file.size > BUNDLE_MAX_BYTES)
		return { ok: false, error: 'Ce fichier est trop lourd : 8 Mo au plus.' }
	try {
		return readBundle(await file.text())
	} catch {
		return { ok: false, error: 'Ce fichier ne peut pas être lu.' }
	}
}

export function ImportAgent({ className }: Props) {
	const input = useRef<HTMLInputElement>(null)
	const [read, setRead] = useState<ReadBundle | null>(null)
	const agents = useTeamAgents().data?.items ?? []
	const importAgent = useImportTeamAgent()
	const navigate = useNavigate()

	const choose = () => input.current?.click()
	const close = () => {
		if (!importAgent.isPending) setRead(null)
	}
	const onFile = async (event: ChangeEvent<HTMLInputElement>) => {
		const file = event.target.files?.[0]
		event.target.value = ''
		if (!file) return
		importAgent.reset()
		setRead(await readFile(file))
	}

	const bundle = read?.ok ? read.bundle : null
	const error = importAgent.isError
		? describeImportError(importAgent.error)
		: read && !read.ok
			? read.error
			: null
	const wanted = bundle?.agent.name.trim().toLowerCase()

	const confirm = () => {
		if (!bundle) return
		importAgent.mutate(
			{ body: bundle },
			{
				onSuccess: (agent) => {
					setRead(null)
					void navigate({
						to: '/agents/$agentId/{-$tab}',
						params: { agentId: agent.id, tab: 'runtime' },
						resetScroll: false,
					})
				},
			},
		)
	}

	return (
		<>
			<Button
				type="button"
				variant="secondary"
				className={className}
				onClick={choose}
			>
				Importer
			</Button>
			<input
				ref={input}
				type="file"
				hidden
				aria-label="Fichier d'agent"
				accept=".json,application/json"
				onChange={(event) => void onFile(event)}
			/>
			<Dialog open={read !== null} onOpenChange={(open) => open || close()}>
				<DialogContent className="max-h-[calc(100dvh-2rem)] max-w-lg">
					<DialogHeader>
						<DialogTitle>
							{bundle
								? `Importer « ${bundle.agent.name} »`
								: 'Importer un agent'}
						</DialogTitle>
						<DialogDescription>
							{bundle
								? bundle.agent.description ||
									'Vérifie ce que contient le fichier.'
								: 'Choisis un fichier exporté depuis la page d’un agent.'}
						</DialogDescription>
					</DialogHeader>
					{error ? <InlineAlert tone="danger">{error}</InlineAlert> : null}
					{bundle ? (
						<div className="min-h-0 flex-1 overflow-y-auto">
							<BundlePreview
								bundle={bundle}
								nameTaken={agents.some(
									(agent) => agent.name.toLowerCase() === wanted,
								)}
							/>
						</div>
					) : null}
					<DialogFooter>
						<Button
							type="button"
							variant="outline"
							disabled={importAgent.isPending}
							onClick={close}
						>
							Annuler
						</Button>
						{bundle ? (
							<Button
								type="button"
								disabled={importAgent.isPending}
								onClick={confirm}
							>
								{importAgent.isPending
									? 'Import en cours…'
									: "Importer l'agent"}
							</Button>
						) : (
							<Button type="button" onClick={choose}>
								Choisir un autre fichier
							</Button>
						)}
					</DialogFooter>
				</DialogContent>
			</Dialog>
		</>
	)
}
