import { type RefObject, useEffect, useRef, useState } from 'react'
import type { PdfDocument } from '#/lib/pdf-document'

const AHEAD = '800px 0px'
const SETTLE_MS = 120

function useWidth(ref: RefObject<HTMLElement | null>): number {
	const [width, setWidth] = useState(0)
	useEffect(() => {
		const element = ref.current
		if (!element) return
		setWidth(element.clientWidth)
		if (typeof ResizeObserver === 'undefined') return
		let timer: ReturnType<typeof setTimeout> | undefined
		const observer = new ResizeObserver(() => {
			clearTimeout(timer)
			timer = setTimeout(() => setWidth(element.clientWidth), SETTLE_MS)
		})
		observer.observe(element)
		return () => {
			clearTimeout(timer)
			observer.disconnect()
		}
	}, [ref])
	return width
}

function useNear(
	ref: RefObject<HTMLElement | null>,
	scroller: RefObject<HTMLElement | null>,
): boolean {
	const [near, setNear] = useState(typeof IntersectionObserver === 'undefined')
	useEffect(() => {
		const element = ref.current
		if (!element || typeof IntersectionObserver === 'undefined') return
		const observer = new IntersectionObserver(
			([entry]) => setNear(entry?.isIntersecting ?? false),
			{ root: scroller.current, rootMargin: AHEAD },
		)
		observer.observe(element)
		return () => observer.disconnect()
	}, [ref, scroller])
	return near
}

function PdfPage({
	pdf,
	number,
	width,
	scroller,
}: {
	pdf: PdfDocument
	number: number
	width: number
	scroller: RefObject<HTMLElement | null>
}) {
	const ref = useRef<HTMLDivElement>(null)
	const near = useNear(ref, scroller)
	const [ratio, setRatio] = useState(pdf.ratio)
	useEffect(() => {
		if (!near) {
			ref.current?.replaceChildren()
			return
		}
		if (width === 0) return
		return pdf.paint(number, width, (canvas, painted) => {
			canvas.className = 'block size-full'
			setRatio(painted)
			ref.current?.replaceChildren(canvas)
		})
	}, [pdf, number, width, near])
	return (
		<div
			ref={ref}
			role="img"
			aria-label={`Page ${number} sur ${pdf.pages}`}
			style={{ aspectRatio: 1 / ratio }}
			className="w-full overflow-hidden rounded-sm bg-white shadow-sm"
		/>
	)
}

/** Les pages d'un PDF, à la largeur disponible ; seules celles proches de l'écran sont dessinées. */
export function PdfPages({ name, pdf }: { name: string; pdf: PdfDocument }) {
	const scroller = useRef<HTMLElement>(null)
	const column = useRef<HTMLDivElement>(null)
	const width = useWidth(column)
	return (
		<section
			ref={scroller}
			aria-label={`Pages de ${name}`}
			// biome-ignore lint/a11y/noNoninteractiveTabindex: a scrollable area must be reachable with the keyboard
			tabIndex={0}
			className="min-h-0 flex-1 overflow-y-auto overscroll-contain p-4 focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-ring"
		>
			<div ref={column} className="grid gap-3">
				{Array.from({ length: pdf.pages }, (_, index) => index + 1).map(
					(number) => (
						<PdfPage
							key={number}
							pdf={pdf}
							number={number}
							width={width}
							scroller={scroller}
						/>
					),
				)}
			</div>
		</section>
	)
}
