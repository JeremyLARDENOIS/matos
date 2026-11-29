import { useState } from 'react'

const AVATAR_SIZE = 16

/** L'avatar GitHub du propriétaire d'un dépôt `owner/nom`. */
export function RepositoryAvatar({ name }: { name: string }) {
	const owner = name.split('/')[0] ?? name
	const [failed, setFailed] = useState(false)
	return failed ? (
		<span
			aria-hidden="true"
			className="grid shrink-0 place-items-center rounded-[4px] bg-secondary text-[9px] font-semibold text-muted-foreground uppercase"
			style={{ width: AVATAR_SIZE, height: AVATAR_SIZE }}
		>
			{owner.slice(0, 1)}
		</span>
	) : (
		<img
			src={`https://github.com/${encodeURIComponent(owner)}.png?size=${AVATAR_SIZE * 2}`}
			alt=""
			width={AVATAR_SIZE}
			height={AVATAR_SIZE}
			loading="lazy"
			referrerPolicy="no-referrer"
			onError={() => setFailed(true)}
			className="shrink-0 rounded-[4px] bg-secondary"
		/>
	)
}

/** Le dépôt `owner/nom`, précédé de l'avatar GitHub de son propriétaire. */
export function RepositoryLabel({ name }: { name: string }) {
	return (
		<span className="flex min-w-0 items-center gap-2">
			<RepositoryAvatar name={name} />
			<span className="truncate">{name}</span>
		</span>
	)
}

/**
 * Les dépôts choisis, en puce : un seul se nomme et se retire d'un clic ; à
 * plusieurs, leurs avatars s'empilent dans une seule puce qui les compte.
 */
export function RepositoryBadge({
	repositories,
	onRemove,
}: {
	repositories: ReadonlyArray<string>
	onRemove: (name: string) => void
}) {
	if (repositories.length === 0) return null
	if (repositories.length === 1) {
		const [name] = repositories
		return (
			<span className="inline-flex h-6 min-w-0 items-center gap-1.5 rounded-full bg-secondary pr-1 pl-2 text-xs text-secondary-foreground">
				<RepositoryAvatar name={name} />
				<span className="truncate">{name}</span>
				<button
					type="button"
					aria-label={`Retirer ${name}`}
					onClick={() => onRemove(name)}
					className="grid size-4 cursor-pointer place-items-center rounded-full text-muted-foreground hover:bg-foreground/10 hover:text-foreground"
				>
					<span aria-hidden="true" className="text-sm leading-none">
						×
					</span>
				</button>
			</span>
		)
	}
	return (
		<span
			title={repositories.join('\n')}
			className="inline-flex h-6 items-center gap-2 rounded-full bg-secondary pr-2.5 pl-1.5 text-xs text-secondary-foreground"
		>
			<span className="flex -space-x-1.5">
				{repositories.slice(0, 4).map((name) => (
					<span
						key={name}
						className="rounded-[5px] ring-2 ring-secondary [&>img]:block"
					>
						<RepositoryAvatar name={name} />
					</span>
				))}
			</span>
			{repositories.length} dépôts
		</span>
	)
}
