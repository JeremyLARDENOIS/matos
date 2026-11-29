import { useCallback, useEffect, useRef, useState } from 'react'
import { isNearBottom } from '#/domain/tasks/ui/agent-turn-model'

function prefersReducedMotion(): boolean {
	return (
		typeof window.matchMedia === 'function' &&
		window.matchMedia('(prefers-reduced-motion: reduce)').matches
	)
}

/** Le temps pendant lequel un nouveau fil se cale en bas, tant que l'utilisateur n'a pas touché au défilement. */
const SETTLE_MS = 2000

export function useStickToBottom(enabled: boolean, resetKey?: string) {
	const [scroller, setScroller] = useState<HTMLElement | null>(null)
	const [content, setContent] = useState<HTMLElement | null>(null)
	const [atBottom, setAtBottom] = useState(true)
	const pinned = useRef(true)
	const following = useRef(enabled)
	const settling = useRef(true)

	useEffect(() => {
		following.current = enabled
	}, [enabled])

	// biome-ignore lint/correctness/useExhaustiveDependencies: `resetKey` et `scroller` relancent la mise en place sans être lus
	useEffect(() => {
		settling.current = true
		const timer = setTimeout(() => {
			settling.current = false
		}, SETTLE_MS)
		return () => clearTimeout(timer)
	}, [resetKey, scroller])

	useEffect(() => {
		if (!scroller) return
		const settled = () => {
			settling.current = false
		}
		for (const event of ['wheel', 'touchmove', 'keydown'] as const) {
			scroller.addEventListener(event, settled, { passive: true })
		}
		const measure = () => {
			const near = isNearBottom(scroller)
			pinned.current = near
			setAtBottom(near)
		}
		measure()
		scroller.addEventListener('scroll', measure, { passive: true })
		const observer =
			typeof ResizeObserver === 'undefined' || !content
				? null
				: new ResizeObserver(() => {
						if (settling.current || (following.current && pinned.current)) {
							scroller.scrollTop = scroller.scrollHeight
						}
					})
		if (content) observer?.observe(content)
		return () => {
			scroller.removeEventListener('scroll', measure)
			for (const event of ['wheel', 'touchmove', 'keydown'] as const) {
				scroller.removeEventListener(event, settled)
			}
			observer?.disconnect()
		}
	}, [scroller, content])

	const scrollToBottom = useCallback(() => {
		if (!scroller) return
		if (typeof scroller.scrollTo === 'function' && !prefersReducedMotion()) {
			scroller.scrollTo({ top: scroller.scrollHeight, behavior: 'smooth' })
		} else {
			scroller.scrollTop = scroller.scrollHeight
		}
	}, [scroller])

	return {
		scrollRef: setScroller,
		contentRef: setContent,
		atBottom,
		scrollToBottom,
	}
}
