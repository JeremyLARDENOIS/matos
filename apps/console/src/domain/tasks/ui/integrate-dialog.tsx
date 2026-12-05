import { type FormEvent, useState } from 'react'
import { Button } from '#/components/ui/button'
import {
	Dialog,
	DialogContent,
	DialogDescription,
	DialogFooter,
	DialogHeader,
	DialogTitle,
} from '#/components/ui/dialog'
import { Field } from '#/components/ui/field'
import { Input } from '#/components/ui/input'
import { RadioGroup, RadioGroupItem } from '#/components/ui/radio-group'
import type { IntegrationMode } from '#/domain/tasks/hooks/use-card-sessions'

export interface IntegrateChoice {
	mode: IntegrationMode
	targetBranch: string
}

interface Props {
	open: boolean
	branch: string
	runnerId: string
	/** Le dernier choix, repris à l'ouverture. */
	initial: IntegrateChoice
	onOpenChange: (open: boolean) => void
	onConfirm: (choice: IntegrateChoice) => void
}

/** Comment intégrer la branche de la session : pull request ou push direct, et dans quelle branche. */
export function IntegrateDialog({
	open,
	branch,
	runnerId,
	initial,
	onOpenChange,
	onConfirm,
}: Props) {
	const [mode, setMode] = useState<IntegrationMode>(initial.mode)
	const [targetBranch, setTargetBranch] = useState(initial.targetBranch)

	const submit = (event: FormEvent) => {
		event.preventDefault()
		onConfirm({ mode, targetBranch })
		onOpenChange(false)
	}

	return (
		<Dialog open={open} onOpenChange={onOpenChange}>
			<DialogContent>
				<form onSubmit={submit} className="grid gap-4">
					<DialogHeader>
						<DialogTitle>Intégrer la branche</DialogTitle>
						<DialogDescription>
							Le runner {runnerId} intègre {branch} avec ses propres accès git,
							après le garde-fou. En cas de conflit, rien n'est poussé.
						</DialogDescription>
					</DialogHeader>
					<Field label="Mode" group>
						<RadioGroup
							value={mode}
							onValueChange={(value) => setMode(value as IntegrationMode)}
						>
							<RadioGroupItem
								value="pull_request"
								label="Pull request"
								description="Pousse la branche et ouvre une pull request avec gh sur le runner (GitHub)."
							/>
							<RadioGroupItem
								value="direct"
								label="Push direct"
								description="Rebase sur la branche cible, puis push en avance rapide, sans jamais forcer."
							/>
						</RadioGroup>
					</Field>
					<Field
						label="Branche cible"
						hint="Vide : la branche par défaut, sinon la branche de départ de la session."
						optional
					>
						<Input
							value={targetBranch}
							onChange={(event) => setTargetBranch(event.target.value)}
							placeholder="main"
							className="font-mono"
						/>
					</Field>
					<DialogFooter>
						<Button
							type="button"
							variant="outline"
							onClick={() => onOpenChange(false)}
						>
							Annuler
						</Button>
						<Button type="submit">Intégrer</Button>
					</DialogFooter>
				</form>
			</DialogContent>
		</Dialog>
	)
}
