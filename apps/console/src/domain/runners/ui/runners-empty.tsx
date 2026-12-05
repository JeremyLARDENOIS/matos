import { Server } from 'lucide-react'
import { EmptyState } from '#/components/layout/empty-state'
import { START_RUNNER_COMMAND } from '#/domain/runners/runner-model'

export function RunnersEmpty() {
	return (
		<EmptyState
			icon={Server}
			title="Aucun runner"
			description="Un runner exécute Claude Code ou Codex sur ta machine ou une VM, avec tes connexions. Lance-le là où les CLI sont installés et connectés ; il apparaît ici dès sa première annonce."
			action={
				<code className="rounded-md border bg-secondary px-3 py-1.5 font-mono text-[12.5px]">
					{START_RUNNER_COMMAND}
				</code>
			}
		/>
	)
}
