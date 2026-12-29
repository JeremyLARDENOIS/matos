import { GitBranch } from 'lucide-react'
import { ComposerChip } from '#/domain/tasks/ui/composer'

/** Les dépôts choisis, une puce chacun, à poser dans `ComposerChips`. */
export function RepositoryChips({
	repositories,
	onChange,
}: {
	repositories: ReadonlyArray<string>
	onChange: (repositories: string[]) => void
}) {
	return repositories.map((name) => (
		<ComposerChip
			key={name}
			icon={<GitBranch aria-hidden="true" />}
			label={name}
			mono
			onRemove={() => onChange(repositories.filter((other) => other !== name))}
		/>
	))
}
