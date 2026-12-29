import { Link, type LinkProps } from '@tanstack/react-router'
import { SectionTitle } from '#/components/layout/section-title'
import type {
	AttentionItem,
	AttentionTarget,
	AttentionTone,
} from '#/domain/dashboard/stats'
import {
	SectionState,
	type SectionStatus,
} from '#/domain/dashboard/ui/section-state'
import { cn } from '#/lib/utils'

const TARGETS: Readonly<Record<AttentionTarget, LinkProps>> = {
	tasks: { to: '/tasks', search: { vue: 'liste', q: '' } },
	runs: { to: '/audit/{-$tab}', params: { tab: 'runs' } },
	approvals: { to: '/approvals' },
}

const DOT: Readonly<Record<AttentionTone, string>> = {
	attention: 'bg-signal-attention',
	danger: 'bg-signal-danger',
}

interface Props {
	status: SectionStatus
	items: ReadonlyArray<AttentionItem>
}

export function AttentionList({ status, items }: Props) {
	return (
		<section aria-labelledby="todo-h">
			<SectionTitle
				id="todo-h"
				title="À traiter"
				description="Ce qui attend une décision humaine."
			/>
			{status === 'ready' && items.length > 0 ? (
				<ul className="m-0 mt-0.5 list-none border-t p-0">
					{items.map((item) => (
						<li
							key={item.target}
							className="flex flex-wrap items-center gap-3.5 border-b py-3"
						>
							<span
								aria-hidden="true"
								className={cn('size-2 flex-none rounded-full', DOT[item.tone])}
							/>
							<span className="min-w-0 flex-[1_1_320px]">
								<span className="block text-[15px] font-medium">
									{item.title}
								</span>
								<span className="mt-0.5 block text-[13px] text-muted-foreground">
									{item.detail}
								</span>
							</span>
							<Link
								{...TARGETS[item.target]}
								className="inline-flex min-h-[30px] flex-none items-center rounded-md bg-secondary px-3.5 text-[13px] font-medium text-foreground squircle hover:bg-rail-accent focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring"
							>
								{item.action}
							</Link>
						</li>
					))}
				</ul>
			) : (
				<SectionState
					status={status}
					empty="Rien n'attend ta décision pour le moment."
					error="Impossible de charger ce qui attend une décision."
				/>
			)}
		</section>
	)
}
