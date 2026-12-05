import { StatusBadge } from '#/components/layout/status-badge'
import { relativeAge } from '#/domain/dashboard/format'
import {
	cliLabel,
	type Runner,
	signedInLabel,
} from '#/domain/runners/runner-model'
import { Tbl, Td, Th, Tr } from '#/domain/sources/ui/kit'
import { cn } from '#/lib/utils'

interface Props {
	items: ReadonlyArray<Runner>
	now: number
}

function Clis({ runner }: { runner: Runner }) {
	if (runner.harnesses.length === 0)
		return <span className="text-muted-foreground">Aucun CLI annoncé</span>
	return (
		<ul className="m-0 grid list-none gap-0.5 p-0">
			{runner.harnesses.map((harness) => (
				<li key={harness.cli} className="whitespace-nowrap">
					<span className="font-medium text-foreground">
						{cliLabel(harness.cli)}
					</span>
					{harness.version ? (
						<span className="ml-1.5 font-mono text-[12px] text-muted-foreground">
							{harness.version}
						</span>
					) : null}
					<span
						className={cn(
							'ml-1.5 text-[12px]',
							harness.signed_in === false
								? 'text-signal-danger'
								: 'text-muted-foreground',
						)}
					>
						· {signedInLabel(harness.signed_in)}
					</span>
				</li>
			))}
		</ul>
	)
}

export function RunnersTable({ items, now }: Props) {
	return (
		<Tbl>
			<thead>
				<tr>
					<Th>Runner</Th>
					<Th>État</Th>
					<Th>Dernier signe</Th>
					<Th>CLI</Th>
				</tr>
			</thead>
			<tbody>
				{items.map((runner) => (
					<Tr key={runner.id}>
						<Td className="max-w-[320px]">
							<div className="truncate font-medium text-foreground">
								{runner.name}
							</div>
							<div className="font-mono text-[11.5px] text-muted-foreground">
								{runner.id}
								{runner.labels.length > 0
									? ` · ${runner.labels.join(', ')}`
									: ''}
							</div>
						</Td>
						<Td>
							<StatusBadge
								tone={runner.online ? 'success' : 'neutral'}
								label={runner.online ? 'En ligne' : 'Hors ligne'}
							/>
						</Td>
						<Td className="whitespace-nowrap text-muted-foreground">
							<time
								dateTime={runner.last_seen_at}
								title={new Date(runner.last_seen_at).toLocaleString('fr-FR')}
							>
								{relativeAge(runner.last_seen_at, now)}
							</time>
						</Td>
						<Td>
							<Clis runner={runner} />
						</Td>
					</Tr>
				))}
			</tbody>
		</Tbl>
	)
}
