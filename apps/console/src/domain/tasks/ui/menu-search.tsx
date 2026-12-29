export function Search({
	value,
	onChange,
	label,
}: {
	value: string
	onChange: (value: string) => void
	label: string
}) {
	return (
		<div className="border-b border-hairline px-3 py-2.5">
			<input
				// biome-ignore lint/a11y/noAutofocus: la recherche vient d'être ouverte par l'utilisateur
				autoFocus
				type="search"
				aria-label={label}
				placeholder="Rechercher"
				value={value}
				onChange={(event) => onChange(event.target.value)}
				onKeyDown={(event) => {
					if (event.key !== 'ArrowDown' && event.key !== 'ArrowUp') {
						event.stopPropagation()
					}
				}}
				className="w-full bg-transparent text-[13px] outline-none placeholder:text-muted-foreground"
			/>
		</div>
	)
}

export function NoResult() {
	return (
		<output className="block px-2 py-3 text-center text-[13px] text-muted-foreground">
			Aucun résultat
		</output>
	)
}
