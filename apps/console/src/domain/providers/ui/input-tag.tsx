import { AudioLines, FileText, Image, type LucideIcon } from 'lucide-react'
import { INPUT_NAMES, type ModelInput } from '#/domain/providers/model-inputs'
import { cn } from '#/lib/utils'

const ICONS: Readonly<Record<ModelInput, LucideIcon>> = {
	audio: AudioLines,
	image: Image,
	pdf: FileText,
}

interface Props {
	input: ModelInput
	/** Devant le nom, par exemple « Demande : ». */
	prefix?: string
	className?: string
}

export function InputTag({ input, prefix, className }: Props) {
	const Icon = ICONS[input]
	return (
		<span
			className={cn(
				'inline-flex shrink-0 items-center gap-1 rounded-sm bg-tile px-1.5 py-px text-[11px] font-medium whitespace-nowrap text-foreground/80',
				className,
			)}
		>
			<Icon aria-hidden="true" className="size-3" />
			{prefix ? `${prefix} ` : null}
			{INPUT_NAMES[input]}
		</span>
	)
}
