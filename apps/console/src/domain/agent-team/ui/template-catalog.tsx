import { Link } from '@tanstack/react-router'
import { PixelCrab } from '#/components/brand/pixel-crab'
import { Skeleton } from '#/components/ui/skeleton'
import type { AgentTemplate } from '#/domain/agent-team/agent-template'
import { cn } from '#/lib/utils'

interface Props {
	status: 'pending' | 'error' | 'success'
	templates: ReadonlyArray<AgentTemplate>
	selected?: string
	onSelect?: (slug: string) => void
}

const GRID =
	'm-0 grid list-none grid-cols-[repeat(auto-fill,minmax(min(220px,100%),1fr))] gap-3 p-0'
const CARD =
	'squircle flex h-full w-full flex-col gap-2 rounded-xl border bg-card p-4 text-left text-foreground transition-colors hover:bg-tile focus-visible:outline-2 focus-visible:outline-ring'

function TemplateBody({ template }: { template: AgentTemplate }) {
	return (
		<>
			<span className="flex items-center gap-2.5">
				<PixelCrab hue={template.hue} scale={2} />
				<span className="grid min-w-0">
					<b className="truncate text-sm font-semibold">{template.name}</b>
					<span className="text-xs text-muted-foreground">{template.role}</span>
				</span>
			</span>
			<span className="text-[13px] text-muted-foreground">
				{template.description}
			</span>
			<span className="mt-auto font-mono text-[11.5px] text-muted-foreground">
				{template.suggested_model}
			</span>
		</>
	)
}

export function TemplateCatalog({
	status,
	templates,
	selected,
	onSelect,
}: Props) {
	if (status === 'error') {
		return (
			<p role="alert" className="m-0 text-signal-danger">
				Impossible de charger les templates.
			</p>
		)
	}
	if (status === 'pending') {
		return (
			<output className={GRID}>
				<span className="sr-only">Chargement des templates…</span>
				{['a', 'b', 'c'].map((key) => (
					<Skeleton key={key} className="h-[148px] rounded-xl squircle" />
				))}
			</output>
		)
	}
	return (
		<ul aria-label="Templates d'agent" className={GRID}>
			{templates.map((template) => (
				<li key={template.slug}>
					{onSelect ? (
						<button
							type="button"
							aria-label={template.name}
							aria-pressed={template.slug === selected}
							onClick={() => onSelect(template.slug)}
							className={cn(
								CARD,
								template.slug === selected &&
									'border-primary bg-primary/5 hover:bg-primary/5',
							)}
						>
							<TemplateBody template={template} />
						</button>
					) : (
						<Link
							to="/agents/nouveau"
							resetScroll={false}
							search={{ gabarit: template.slug }}
							aria-label={template.name}
							className={CARD}
						>
							<TemplateBody template={template} />
						</Link>
					)}
				</li>
			))}
		</ul>
	)
}
