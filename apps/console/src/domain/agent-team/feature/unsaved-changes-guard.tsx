import { useBlocker } from '@tanstack/react-router'
import {
	AlertDialog,
	AlertDialogAction,
	AlertDialogCancel,
	AlertDialogContent,
	AlertDialogDescription,
	AlertDialogFooter,
	AlertDialogHeader,
	AlertDialogTitle,
} from '#/components/ui/alert-dialog'

interface Props {
	active: boolean
	path: string
	title: string
	description: string
}

export function UnsavedChangesGuard({
	active,
	path,
	title,
	description,
}: Props) {
	const blocker = useBlocker({
		shouldBlockFn: ({ next }) =>
			next.pathname !== path && !next.pathname.startsWith(`${path}/`),
		enableBeforeUnload: active,
		disabled: !active,
		withResolver: true,
	})
	return (
		<AlertDialog
			open={blocker.status === 'blocked'}
			onOpenChange={(open) => (open ? undefined : blocker.reset?.())}
		>
			<AlertDialogContent>
				<AlertDialogHeader>
					<AlertDialogTitle>{title}</AlertDialogTitle>
					<AlertDialogDescription>{description}</AlertDialogDescription>
				</AlertDialogHeader>
				<AlertDialogFooter>
					<AlertDialogCancel>Continuer à modifier</AlertDialogCancel>
					<AlertDialogAction onClick={() => blocker.proceed?.()}>
						Abandonner
					</AlertDialogAction>
				</AlertDialogFooter>
			</AlertDialogContent>
		</AlertDialog>
	)
}
