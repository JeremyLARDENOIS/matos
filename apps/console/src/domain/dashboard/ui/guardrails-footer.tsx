import { Link } from '@tanstack/react-router'
import type { ReactNode } from 'react'

interface Figure {
	value: ReactNode
	label: string
}

interface Props {
	figures: ReadonlyArray<Figure>
	days: number
}

export function GuardrailsFooter({ figures, days }: Props) {
	return (
		<footer className="flex flex-wrap items-center gap-x-7 gap-y-2.5 border-t pt-5 text-[13px] text-muted-foreground">
			<span className="font-medium text-foreground">
				Garde-fous · {days} jours
			</span>
			{figures.map((figure) => (
				<span key={figure.label}>
					<span className="font-semibold text-foreground figures">
						{figure.value}
					</span>{' '}
					{figure.label}
				</span>
			))}
			<Link
				to="/audit/{-$tab}"
				className="ml-auto rounded-sm text-link hover:text-foreground focus-visible:outline-2 focus-visible:outline-ring"
			>
				Journal d'audit
			</Link>
		</footer>
	)
}
