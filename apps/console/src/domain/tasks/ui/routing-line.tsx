import { Sparkles } from 'lucide-react'
import { PixelCrab } from '#/components/brand/pixel-crab'
import {
	DropdownMenu,
	DropdownMenuContent,
	DropdownMenuLabel,
	DropdownMenuRadioGroup,
	DropdownMenuRadioItem,
	DropdownMenuTrigger,
} from '#/components/ui/dropdown-menu'
import type { MenuAgent } from '#/domain/tasks/ui/agent-menu'

interface Props {
	agentName: string
	detail: string
	agents: ReadonlyArray<MenuAgent>
	currentId: string
	pending: boolean
	onChange: (agentId: string) => void
}

export function RoutingLine({
	agentName,
	detail,
	agents,
	currentId,
	pending,
	onChange,
}: Props) {
	return (
		<p className="m-0 flex flex-wrap items-center gap-x-1.5 gap-y-1 text-[13px] text-muted-foreground">
			<Sparkles aria-hidden="true" className="size-3.5 shrink-0" />
			<span>
				Confié à <b className="font-medium text-foreground">{agentName}</b>
				{detail ? ` : ${detail}` : null}
			</span>
			<span aria-hidden="true">·</span>
			<DropdownMenu>
				<DropdownMenuTrigger
					disabled={pending}
					className="cursor-pointer rounded-md font-medium text-link outline-none hover:underline focus-visible:outline-2 focus-visible:outline-ring disabled:cursor-default disabled:opacity-60"
				>
					Changer
				</DropdownMenuTrigger>
				<DropdownMenuContent
					align="start"
					className="squircle max-h-72 w-64 overflow-auto rounded-xl"
				>
					<DropdownMenuLabel>Confier à un autre agent</DropdownMenuLabel>
					<DropdownMenuRadioGroup
						value={currentId}
						onValueChange={(agentId) => {
							if (agentId !== currentId) onChange(agentId)
						}}
					>
						{agents.map((agent) => (
							<DropdownMenuRadioItem key={agent.id} value={agent.id}>
								<PixelCrab hue={agent.hue} />
								<span className="truncate text-[13px]">{agent.name}</span>
							</DropdownMenuRadioItem>
						))}
					</DropdownMenuRadioGroup>
				</DropdownMenuContent>
			</DropdownMenu>
		</p>
	)
}
