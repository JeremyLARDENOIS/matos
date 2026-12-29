import { cn } from '#/lib/utils'

export type CrabGear = 'none' | 'hat' | 'paper' | 'clock' | 'badge'

interface Props {
	hue: number
	gear?: CrabGear
	/** Taille d'un pixel, en px : la grille fait 20 × 19 pixels. */
	scale?: number
	/** Nom lu par les lecteurs d'écran ; absent, le crabe est décoratif. */
	label?: string
	className?: string
}

interface Pixel {
	x: number
	y: number
	fill: string
}

const BODY = [
	'LL............LL',
	'L.L..WW..WW..L.L',
	'LLL..WK..KW..LLL',
	'.L....L..L....L.',
	'.L...TTTTTT...L.',
	'..L.TTTTTTTT.L..',
	'...SSSSSSSSSS...',
	'..SSSSSSSSSSSS..',
	'..SSSSSKKSSSSS..',
	'..ssssssssssss..',
	'...ssssssssss...',
	'..L.L......L.L..',
	'.L..L......L..L.',
]

const INK = 'var(--crab-ink)'
const EYE = 'var(--crab-eye)'
const GOLD = 'var(--crab-gold)'

const GEAR: Record<
	Exclude<CrabGear, 'none'>,
	{ rows: string[]; x: number; y: number; palette: Record<string, string> }
> = {
	hat: {
		rows: ['..YYYY..', '.YYYYYY.', 'yyyyyyyy'],
		x: 6,
		y: 2,
		palette: { Y: GOLD, y: 'var(--crab-gold-deep)' },
	},
	paper: {
		rows: ['bbbbb', 'bwwwb', 'bBBwb', 'bwwwb', 'bBBBb', 'bwwwb', 'bbbbb'],
		x: 15,
		y: 11,
		palette: { b: 'var(--crab-paper)', w: EYE, B: 'var(--primary)' },
	},
	clock: {
		rows: ['.oooo.', 'owwwKo', 'owwKwo', 'owKKwo', 'owwwwo', '.oooo.'],
		x: 7,
		y: 0,
		palette: { o: 'var(--primary)', w: EYE, K: INK },
	},
	badge: {
		rows: ['.g.', 'ggg', '.g.'],
		x: 9,
		y: 12,
		palette: { g: GOLD },
	},
}

function paint(
	rows: ReadonlyArray<string>,
	x: number,
	y: number,
	palette: Readonly<Record<string, string>>,
): Pixel[] {
	return rows.flatMap((row, dy) =>
		[...row].flatMap((key, dx) => {
			const fill = palette[key]
			return fill ? [{ x: x + dx, y: y + dy, fill }] : []
		}),
	)
}

export function crabPixels(hue: number, gear: CrabGear = 'none'): Pixel[] {
	const top = (hue + 200) % 360
	const body = paint(BODY, 2, 5, {
		L: `hsl(${hue} 62% 58%)`,
		T: `hsl(${top} 70% 76%)`,
		S: `hsl(${hue} 72% 66%)`,
		s: `hsl(${hue} 60% 54%)`,
		W: EYE,
		K: INK,
	})
	if (gear === 'none') return body
	const { rows, x, y, palette } = GEAR[gear]
	const cells = new Map(body.map((pixel) => [`${pixel.x}-${pixel.y}`, pixel]))
	for (const pixel of paint(rows, x, y, palette)) {
		cells.set(`${pixel.x}-${pixel.y}`, pixel)
	}
	return [...cells.values()]
}

/** Crabe en pixel art de la maquette Studio, teinte tirée du nom de l'agent. */
export function PixelCrab({
	hue,
	gear = 'none',
	scale = 1,
	label,
	className,
}: Props) {
	return (
		<svg
			viewBox="0 0 20 19"
			width={20 * scale}
			height={19 * scale}
			shapeRendering="crispEdges"
			className={cn('block shrink-0', className)}
			role={label ? 'img' : undefined}
			aria-label={label}
			aria-hidden={label ? undefined : true}
		>
			{label ? <title>{label}</title> : null}
			{crabPixels(hue, gear).map((pixel) => (
				<rect
					key={`${pixel.x}-${pixel.y}`}
					x={pixel.x}
					y={pixel.y}
					width="1"
					height="1"
					fill={pixel.fill}
				/>
			))}
		</svg>
	)
}
