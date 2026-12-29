import { useNavigate } from '@tanstack/react-router'
import { type ReactNode, useRef } from 'react'
import { Dialog, DialogContent } from '#/components/ui/dialog'
import type { AgentFilter } from '#/domain/agent-team/agent-filters'
import { cn } from '#/lib/utils'

interface Props {
	filter?: AgentFilter
	locked?: boolean
	className?: string
	children: (close: () => void) => ReactNode
}

function focusInPlace(target: EventTarget | null) {
	if (target instanceof HTMLElement) target.focus({ preventScroll: true })
}

export function AgentsListDialog({
	filter,
	locked = false,
	className,
	children,
}: Props) {
	const navigate = useNavigate()
	const opener = useRef<Element | null>(null)
	const content = useRef<HTMLDivElement>(null)

	const close = () => {
		if (locked) return
		void navigate({
			to: '/agents',
			search: { filtre: filter },
			resetScroll: false,
		})
	}

	return (
		<Dialog open onOpenChange={(open) => (open ? undefined : close())}>
			<DialogContent
				ref={content}
				aria-describedby={undefined}
				onOpenAutoFocus={(event) => {
					event.preventDefault()
					opener.current = document.activeElement
					focusInPlace(
						content.current?.querySelector('[data-initial-focus]') ??
							content.current,
					)
				}}
				onEscapeKeyDown={(event) => {
					if (
						event.target instanceof Element &&
						event.target.closest('[data-escape-cancels]')
					)
						event.preventDefault()
				}}
				onCloseAutoFocus={(event) => {
					event.preventDefault()
					focusInPlace(opener.current)
				}}
				className={cn(
					'h-[calc(100dvh-1rem)] w-[calc(100%-1rem)] max-w-none gap-0 overflow-hidden bg-background p-0 text-foreground outline-none',
					className,
				)}
			>
				{children(close)}
			</DialogContent>
		</Dialog>
	)
}
