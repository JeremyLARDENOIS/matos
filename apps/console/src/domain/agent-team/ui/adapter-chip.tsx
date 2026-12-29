import { chipOf } from '#/domain/agent-team/harness'
import { cn } from '#/lib/utils'

interface Props {
	adapter: string
	className?: string
}

export function AdapterChip({ adapter, className }: Props) {
	const known = chipOf(adapter)
	return (
		<span
			aria-hidden="true"
			className={cn(
				'inline-grid size-[26px] shrink-0 place-items-center rounded-sm text-[11px] font-bold text-white',
				className,
			)}
			style={{
				backgroundColor: known ? `hsl(${known.hue} 55% 42%)` : 'var(--faint)',
			}}
		>
			{known?.initial ?? '?'}
		</span>
	)
}
