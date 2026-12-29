import { cn } from '#/lib/utils'

export type SectionStatus = 'loading' | 'error' | 'ready'

export function statusOf(query: {
	isPending: boolean
	isError: boolean
}): SectionStatus {
	if (query.isError) return 'error'
	return query.isPending ? 'loading' : 'ready'
}

interface Props {
	status: SectionStatus
	empty: string
	error: string
	className?: string
}

export function SectionState({ status, empty, error, className }: Props) {
	const style = cn('m-0 block text-[15px] text-muted-foreground', className)
	if (status === 'error') {
		return (
			<p role="alert" className={style}>
				{error}
			</p>
		)
	}
	return (
		<output className={style}>
			{status === 'loading' ? 'Chargement…' : empty}
		</output>
	)
}
