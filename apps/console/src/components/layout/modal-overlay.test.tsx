import { render } from '@testing-library/react'
import { describe, expect, it } from 'vitest'
import { CommandPalette } from '#/components/layout/command-palette'
import {
	AlertDialog,
	AlertDialogContent,
	AlertDialogDescription,
	AlertDialogTitle,
} from '#/components/ui/alert-dialog'
import {
	Dialog,
	DialogContent,
	DialogDescription,
	DialogTitle,
} from '#/components/ui/dialog'
import {
	Sheet,
	SheetContent,
	SheetDescription,
	SheetTitle,
} from '#/components/ui/sheet'

const MODALS = {
	dialog: (
		<Dialog open>
			<DialogContent>
				<DialogTitle>Titre</DialogTitle>
				<DialogDescription>Texte</DialogDescription>
			</DialogContent>
		</Dialog>
	),
	'alert-dialog': (
		<AlertDialog open>
			<AlertDialogContent>
				<AlertDialogTitle>Titre</AlertDialogTitle>
				<AlertDialogDescription>Texte</AlertDialogDescription>
			</AlertDialogContent>
		</AlertDialog>
	),
	sheet: (
		<Sheet open>
			<SheetContent>
				<SheetTitle>Titre</SheetTitle>
				<SheetDescription>Texte</SheetDescription>
			</SheetContent>
		</Sheet>
	),
	'command-palette': (
		<CommandPalette
			open
			onOpenChange={() => {}}
			commands={[]}
			onRun={() => {}}
		/>
	),
}

describe('modal overlays', () => {
	it.each(Object.entries(MODALS))(
		'%s dims the page with a neutral black',
		(_name, modal) => {
			const { baseElement } = render(modal)
			const overlay = baseElement.querySelector('.fixed.inset-0')
			expect(overlay?.classList.contains('bg-black/50')).toBe(true)
		},
	)
})
