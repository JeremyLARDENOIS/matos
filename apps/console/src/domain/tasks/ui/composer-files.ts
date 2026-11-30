import type { ClipboardEvent, DragEvent } from 'react'

export function fileGestures(add: (files: File[]) => void) {
	return {
		onDragOver: (event: DragEvent) => {
			if (event.dataTransfer.types.includes('Files')) event.preventDefault()
		},
		onDrop: (event: DragEvent) => {
			const files = Array.from(event.dataTransfer.files)
			if (files.length === 0) return
			event.preventDefault()
			add(files)
		},
		onPaste: (event: ClipboardEvent) => {
			const files = Array.from(event.clipboardData.files)
			if (files.length === 0) return
			event.preventDefault()
			add(files)
		},
	}
}
