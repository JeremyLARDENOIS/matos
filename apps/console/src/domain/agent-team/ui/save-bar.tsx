import { Button } from '#/components/ui/button'

interface Props {
	onCancel: () => void
	onSave: () => void
	busy?: boolean
}

export function SaveBar({ onCancel, onSave, busy = false }: Props) {
	return (
		<div className="sticky bottom-4 z-10 mt-3 flex items-center gap-2 rounded-md border bg-secondary px-3 py-[9px] shadow-lg">
			<span>Modifications non enregistrées</span>
			<span className="flex-1" />
			<Button type="button" variant="outline" onClick={onCancel}>
				Annuler
			</Button>
			<Button type="button" disabled={busy} onClick={onSave}>
				Enregistrer
			</Button>
		</div>
	)
}
