import { Link, type LinkProps } from '@tanstack/react-router'
import { type CrabGear, PixelCrab } from '#/components/brand/pixel-crab'
import { SectionTitle } from '#/components/layout/section-title'
import { cn } from '#/lib/utils'

interface Start {
	title: string
	sub: string
	hue: number
	gear: CrabGear
	tilt: string
	line: string
	link: LinkProps
}

const STARTS: ReadonlyArray<Start> = [
	{
		title: 'Déposer un transcript',
		sub: 'Les agents en tirent des cartes',
		hue: 286,
		gear: 'paper',
		tilt: '-rotate-6',
		line: 'left-[28%]',
		link: { to: '/transcripts/nouveau' },
	},
	{
		title: 'Lancer un chantier',
		sub: 'Confier une carte à l’Exécutant',
		hue: 124,
		gear: 'hat',
		tilt: 'rotate-0',
		line: 'left-[72%]',
		link: { to: '/worksites' },
	},
	{
		title: 'Créer une routine',
		sub: 'Réagir à un événement',
		hue: 80,
		gear: 'clock',
		tilt: 'rotate-0',
		line: 'left-[22%]',
		link: { to: '/routines/nouvelle' },
	},
	{
		title: 'Recruter un agent',
		sub: 'Rôle, modèle, permissions',
		hue: 46,
		gear: 'badge',
		tilt: 'rotate-[7deg]',
		line: 'left-[64%]',
		link: { to: '/agents/nouveau' },
	},
]

export function StartTiles() {
	return (
		<section aria-labelledby="start-h">
			<SectionTitle
				id="start-h"
				title="Commencer"
				description="Choisis un point de départ."
			/>
			<div className="mt-2 grid grid-cols-[repeat(auto-fit,minmax(200px,1fr))] gap-3.5">
				{STARTS.map((start) => (
					<Link
						key={start.title}
						{...start.link}
						className="relative flex h-[300px] flex-col justify-end overflow-hidden rounded-xl bg-tile p-4 text-foreground squircle hover:bg-secondary focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring"
					>
						<span
							aria-hidden="true"
							className="absolute inset-x-0 top-28 h-px bg-border"
						/>
						<span
							aria-hidden="true"
							className={cn(
								'absolute top-0 bottom-24 w-px bg-border',
								start.line,
							)}
						/>
						<span
							aria-hidden="true"
							className="absolute top-[108px] left-6 size-[9px] rotate-45 bg-border"
						/>
						<span
							aria-hidden="true"
							className="absolute top-12 right-[30px] size-1 rounded-full bg-foreground"
						/>
						<span
							aria-hidden="true"
							className="absolute top-[150px] left-10 size-1 rounded-full bg-foreground"
						/>
						<span
							aria-hidden="true"
							className={cn(
								'absolute top-[38px] left-1/2 -ml-[60px] grid size-[120px] place-items-center rounded-sm bg-card shadow-raised',
								start.tilt,
							)}
						>
							<PixelCrab hue={start.hue} gear={start.gear} scale={4} />
						</span>
						<span className="relative text-base font-medium">
							{start.title}
						</span>
						<span className="relative mt-1 text-[13px] text-muted-foreground">
							{start.sub}
						</span>
					</Link>
				))}
			</div>
		</section>
	)
}
