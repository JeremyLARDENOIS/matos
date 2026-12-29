import { Tabs } from 'radix-ui'
import type { ReactNode } from 'react'
import { SectionTitle } from '#/components/layout/section-title'
import { ACTIVITY_MODES, type ActivityMode } from '#/domain/dashboard/activity'
import {
	SectionState,
	type SectionStatus,
} from '#/domain/dashboard/ui/section-state'
import { cn } from '#/lib/utils'

export interface Kpi {
	label: string
	value: ReactNode
	sub?: string
	attention?: boolean
}

interface Props {
	mode: ActivityMode
	onModeChange: (mode: ActivityMode) => void
	kpis: ReadonlyArray<Kpi>
	status: SectionStatus
	caption: string
	bars: ReadonlyArray<{ day: string; height: number }>
	axis: ReadonlyArray<string>
}

const TODAY = "Aujourd'hui"

function isMode(value: string): value is ActivityMode {
	return ACTIVITY_MODES.some((m) => m.id === value)
}

export function ActivitySection({
	mode,
	onModeChange,
	kpis,
	status,
	caption,
	bars,
	axis,
}: Props) {
	const labels = axis.map((label, index) =>
		index === axis.length - 1 ? TODAY : label,
	)
	return (
		<Tabs.Root
			asChild
			value={mode}
			onValueChange={(value) => {
				if (isMode(value)) onModeChange(value)
			}}
		>
			<section aria-labelledby="act-h">
				<SectionTitle
					id="act-h"
					title="Activité"
					description="Les 14 derniers jours."
					className="mb-0"
					actions={
						<Tabs.List
							aria-label="Mesure"
							className="flex rounded-md bg-secondary p-0.5 squircle"
						>
							{ACTIVITY_MODES.map((m) => (
								<Tabs.Trigger
									key={m.id}
									value={m.id}
									className="min-h-[30px] cursor-pointer rounded-sm px-3 text-[13px] font-medium text-foreground focus-visible:outline-2 focus-visible:outline-ring data-[state=active]:bg-card data-[state=active]:font-semibold data-[state=active]:shadow-xs"
								>
									{m.label}
								</Tabs.Trigger>
							))}
						</Tabs.List>
					}
				/>
				<dl className="m-0 mt-5 grid grid-cols-[repeat(auto-fit,minmax(170px,1fr))] gap-5">
					{kpis.map((kpi) => (
						<div key={kpi.label}>
							<dt className="text-[13px] text-muted-foreground">{kpi.label}</dt>
							<dd
								className={cn(
									'm-0 mt-1.5 text-[32px] leading-none font-semibold tracking-[-0.04em] figures',
									kpi.attention && 'text-signal-attention-ink',
								)}
							>
								{kpi.value}
							</dd>
							{kpi.sub ? (
								<dd className="m-0 mt-1 text-[13px] text-muted-foreground">
									{kpi.sub}
								</dd>
							) : null}
						</div>
					))}
				</dl>
				{ACTIVITY_MODES.map((m) => (
					<Tabs.Content
						key={m.id}
						value={m.id}
						className="mt-5 rounded-xl bg-tile p-4 squircle focus-visible:outline-2 focus-visible:outline-ring"
					>
						{status === 'ready' && bars.length > 0 ? (
							<>
								<p className="m-0 text-[13px] text-foreground">{caption}</p>
								<div
									role="img"
									aria-label={m.chartLabel}
									className="mt-4 flex h-[150px] items-end gap-2"
								>
									{bars.map((bar, index) => (
										<div
											key={bar.day}
											className={cn(
												'flex-1 rounded-[4px]',
												index === bars.length - 1
													? 'bg-primary'
													: 'bg-foreground/12',
											)}
											style={{ height: `${bar.height}%` }}
										/>
									))}
								</div>
							</>
						) : (
							<SectionState
								status={status}
								empty="Aucune activité sur la période."
								error="Impossible de charger l'activité."
								className="grid h-[187px] place-items-center text-[13px]"
							/>
						)}
						<div className="mt-2.5 flex justify-between text-xs text-muted-foreground">
							{labels.map((label) => (
								<span key={label}>{label}</span>
							))}
						</div>
					</Tabs.Content>
				))}
			</section>
		</Tabs.Root>
	)
}
