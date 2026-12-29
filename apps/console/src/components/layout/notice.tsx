import { useCallback, useEffect, useState } from 'react'
import { createPortal } from 'react-dom'

/** Message de retour après une action, effacé tout seul. Remplace les toasts des maquettes. */
export function useNotice(
	durationMs = 4000,
): [string | null, (message: string) => void] {
	const [message, setMessage] = useState<string | null>(null)
	useEffect(() => {
		if (message === null) return
		const timer = setTimeout(() => setMessage(null), durationMs)
		return () => clearTimeout(timer)
	}, [message, durationMs])
	const notify = useCallback((next: string) => setMessage(next), [])
	return [message, notify]
}

/** Zone vive annoncée aux lecteurs d'écran, posée en bas à droite de l'écran, devant les modales. */
export function Notice({ message }: { message: string | null | undefined }) {
	if (typeof document === 'undefined') return null
	return createPortal(
		<output
			aria-live="polite"
			className={
				message
					? 'pointer-events-none fixed right-4 bottom-4 z-[70] block max-w-[min(360px,calc(100vw-2rem))] animate-in rounded-lg bg-foreground px-3.5 py-2 font-medium text-[13px] text-background shadow-float fade-in-0 slide-in-from-bottom-2'
					: 'sr-only'
			}
		>
			{message}
		</output>,
		document.body,
	)
}
