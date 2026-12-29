import { AudioLines, FileText, Film } from 'lucide-react'
import { isAudio, isVideo } from '#/domain/tasks/attachments'

export function FileIcon({
	mediaType,
	className,
}: {
	mediaType: string
	className?: string
}) {
	const Icon = isAudio(mediaType)
		? AudioLines
		: isVideo(mediaType)
			? Film
			: FileText
	return <Icon aria-hidden="true" className={className} />
}
