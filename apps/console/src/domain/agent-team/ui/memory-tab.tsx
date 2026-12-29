import { Trash2 } from 'lucide-react'
import type { Schemas } from '#/api/api.client'
import { Button } from '#/components/ui/button'
import { memoryAuthor, memoryLines } from '#/domain/agent-team/agent-memory'
import { CTL } from '#/domain/agent-team/ui/field-row'
import { DetailSection } from '#/domain/agent-team/ui/panel'
import { DETAIL_ROW, Empty } from '#/domain/agent-team/ui/rows'
import { relativeAge } from '#/domain/dashboard/format'
import { cn } from '#/lib/utils'

interface Props {
	memory: Schemas.TeamAgentMemoryResponse | undefined
	loading: boolean
	error: boolean
	saving: boolean
	draft: string | null
	onDraftChange: (draft: string | null) => void
	onRemoveLine: (index: number) => void
	onSave: (content: string) => void
}

export function MemoryTab({
	memory,
	loading,
	error,
	saving,
	draft,
	onDraftChange,
	onRemoveLine,
	onSave,
}: Props) {
	const content = memory?.content ?? ''
	const lines = memoryLines(content)
	const editing = draft !== null

	return (
		<DetailSection
			title="Mémoire"
			description="Notes que l'agent consulte à chaque exécution, sans les suivre comme des instructions. Ses exécutions y ajoutent ce qu'elles apprennent du dépôt."
			flush
			actions={
				editing || loading || error ? null : (
					<Button
						type="button"
						variant="outline"
						size="sm"
						onClick={() => onDraftChange(content)}
					>
						Éditer
					</Button>
				)
			}
		>
			{error ? (
				<p role="alert" className="m-0 px-4 py-3 text-signal-danger">
					Impossible de charger la mémoire.
				</p>
			) : loading ? (
				<output className="m-0 block px-4 py-3 text-muted-foreground">
					Chargement de la mémoire…
				</output>
			) : editing ? (
				<div className="grid gap-3 p-4">
					<textarea
						aria-label="Mémoire"
						className={cn(CTL, 'font-mono text-[11.5px]')}
						rows={16}
						maxLength={8000}
						value={draft}
						onChange={(event) => onDraftChange(event.target.value)}
					/>
					<div className="flex justify-end gap-2">
						<Button
							type="button"
							variant="outline"
							disabled={saving}
							onClick={() => onDraftChange(null)}
						>
							Annuler
						</Button>
						<Button
							type="button"
							disabled={saving}
							onClick={() => onSave(draft)}
						>
							Enregistrer
						</Button>
					</div>
				</div>
			) : lines.length === 0 ? (
				<Empty title="Mémoire vide">
					Les exécutions de l'agent y noteront ce qu'elles apprennent du dépôt.
				</Empty>
			) : (
				<ul aria-label="Lignes de la mémoire" className="m-0 list-none p-0">
					{lines.map((line) => (
						<li key={line.index} className={DETAIL_ROW}>
							<span className="min-w-0 flex-1 font-mono text-[12px] whitespace-pre-wrap [overflow-wrap:anywhere]">
								{line.text}
							</span>
							<Button
								type="button"
								variant="ghost"
								size="icon-sm"
								disabled={saving}
								aria-label={`Supprimer la ligne « ${line.text.trim()} »`}
								onClick={() => onRemoveLine(line.index)}
							>
								<Trash2 aria-hidden="true" />
							</Button>
						</li>
					))}
				</ul>
			)}
			{memory?.updated_by && memory.updated_at && !editing ? (
				<p className="m-0 border-t px-4 py-2.5 text-[12px] text-muted-foreground">
					Mis à jour par {memoryAuthor(memory.updated_by)} ·{' '}
					{relativeAge(memory.updated_at)}
				</p>
			) : null}
		</DetailSection>
	)
}
