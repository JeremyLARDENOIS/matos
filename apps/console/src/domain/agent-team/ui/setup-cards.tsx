import { Link } from '@tanstack/react-router'
import {
	Building2,
	FolderGit2,
	LifeBuoy,
	type LucideIcon,
	Plug,
	ShieldCheck,
	Sparkles,
} from 'lucide-react'
import type { ReactNode } from 'react'
import { CrabAvatar } from '#/components/crab-avatar'
import {
	type AgentForm,
	AUTONOMY_LEVELS,
} from '#/domain/agent-team/agent-config'
import type { AgentTabId } from '#/domain/agent-team/agent-tabs'
import { type Harness, harnessOfModel } from '#/domain/agent-team/harness'
import {
	currentProviderLabel,
	modelLabel,
} from '#/domain/agent-team/model-choice'
import type { TeamAgent } from '#/domain/agent-team/team-agent'
import { AdapterChip } from '#/domain/agent-team/ui/adapter-chip'
import { DetailSection } from '#/domain/agent-team/ui/panel'
import type { ProviderList } from '#/domain/providers/hooks/use-provider-list'
import { ProviderLogo } from '#/domain/providers/ui/provider-logo'
import { cn } from '#/lib/utils'

const MAX_SUBS = 5
const MAX_NAMES = 4

function TabLink({
	agentId,
	tab,
	children,
}: {
	agentId: string
	tab: AgentTabId
	children: ReactNode
}) {
	return (
		<Link
			to="/agents/$agentId/{-$tab}"
			resetScroll={false}
			params={{ agentId, tab }}
		>
			{children}
		</Link>
	)
}

function IconTile({ children }: { children: ReactNode }) {
	return (
		<span
			aria-hidden="true"
			className="grid size-7 shrink-0 place-items-center rounded-md bg-secondary text-muted-foreground"
		>
			{children}
		</span>
	)
}

function SetupRow({
	visual,
	label,
	children,
}: {
	visual: ReactNode
	label: string
	children: ReactNode
}) {
	return (
		<div className="flex min-w-0 items-center gap-3">
			<IconTile>{visual}</IconTile>
			<div className="min-w-0 flex-1 leading-tight">
				<dt className="truncate text-[12px] text-muted-foreground">{label}</dt>
				<dd className="m-0 font-medium [overflow-wrap:anywhere]">{children}</dd>
			</div>
		</div>
	)
}

interface ConfigurationProps {
	agentId: string
	form: AgentForm
	adapter: string
	harnesses: ReadonlyArray<Harness>
	providers: ProviderList
}

export function ConfigurationCard({
	agentId,
	form,
	adapter,
	harnesses,
	providers,
}: ConfigurationProps) {
	const logoOf = (providerKey: string, model: string) =>
		providers.providers.find(({ id }) => id === providerKey)?.type ??
		harnessOfModel(harnesses, model)?.provider ??
		'anthropic'
	const autonomy = AUTONOMY_LEVELS.find(({ value }) => value === form.autonomy)
	return (
		<DetailSection
			title="Configuration"
			actions={
				<TabLink agentId={agentId} tab="runtime">
					Configurer
				</TabLink>
			}
		>
			<dl className="m-0 flex flex-col gap-2">
				<SetupRow
					visual={<ProviderLogo type={logoOf(form.providerKey, form.model)} />}
					label={currentProviderLabel(form.providerKey, providers)}
				>
					{form.model ? modelLabel(form.model) : 'Modèle par défaut'}
				</SetupRow>
				{form.fallbackModel ? (
					<SetupRow
						visual={<LifeBuoy className="size-4" />}
						label="Modèle de repli"
					>
						{modelLabel(form.fallbackModel)}
					</SetupRow>
				) : null}
				<SetupRow
					visual={<AdapterChip adapter={adapter} className="size-[22px]" />}
					label="Environnement d'exécution"
				>
					{adapter}
				</SetupRow>
				{autonomy ? (
					<SetupRow
						visual={<ShieldCheck className="size-4" />}
						label="Autonomie"
					>
						{autonomy.label}
					</SetupRow>
				) : null}
			</dl>
		</DetailSection>
	)
}

function AgentNode({ agent, sub }: { agent: TeamAgent; sub?: string }) {
	return (
		<Link
			to="/agents/$agentId/{-$tab}"
			resetScroll={false}
			params={{ agentId: agent.id }}
			title={agent.name}
			className="flex w-[92px] min-w-0 flex-col items-center rounded-md p-0.5 text-center hover:bg-secondary/60 focus-visible:outline-2 focus-visible:outline-ring"
		>
			<CrabAvatar hue={agent.hue} size={24} />
			<span className="w-full truncate text-[12.5px]">{agent.name}</span>
			{sub ? (
				<span className="w-full truncate text-[11.5px] text-muted-foreground">
					{sub}
				</span>
			) : null}
		</Link>
	)
}

const Stem = () => (
	<span aria-hidden="true" className="h-2.5 w-px bg-foreground/25" />
)

interface TeamProps {
	agent: TeamAgent
	parent: TeamAgent | undefined
	subs: ReadonlyArray<TeamAgent>
}

export function TeamCard({ agent, parent, subs }: TeamProps) {
	const more = subs.length - MAX_SUBS
	return (
		<DetailSection
			title="Équipe"
			actions={
				<TabLink agentId={agent.id} tab="team">
					Gérer
				</TabLink>
			}
		>
			<div className="flex h-full flex-col items-center justify-center">
				{parent ? (
					<AgentNode agent={parent} />
				) : (
					<span className="flex flex-col items-center text-[12.5px] text-muted-foreground">
						<Building2 aria-hidden="true" className="size-4" />
						Aucun agent parent
					</span>
				)}
				<Stem />
				<div className="flex max-w-full items-center gap-2 rounded-md border border-primary/40 bg-primary/6 px-2.5 py-1">
					<CrabAvatar hue={agent.hue} size={22} />
					<span className="min-w-0 leading-snug">
						<b className="block truncate font-semibold">{agent.name}</b>
						<span className="block truncate text-[12px] text-muted-foreground">
							{agent.role}
						</span>
					</span>
				</div>
				<Stem />
				{subs.length === 0 ? (
					<span className="text-[12.5px] text-muted-foreground">
						Aucun sous-agent
					</span>
				) : (
					<div
						className={cn(
							'flex max-w-full flex-wrap justify-center gap-1',
							subs.length > 1 && 'border-t border-foreground/25 pt-2',
						)}
					>
						{subs.slice(0, MAX_SUBS).map((sub) => (
							<AgentNode key={sub.id} agent={sub} />
						))}
						{more > 0 ? (
							<span className="self-center px-2 text-[12.5px] text-muted-foreground">
								+{more}
							</span>
						) : null}
					</div>
				)}
			</div>
		</DetailSection>
	)
}

function AccessRow({
	icon: Icon,
	label,
	names,
	agentId,
	tab,
}: {
	icon: LucideIcon
	label: string
	names: ReadonlyArray<string>
	agentId: string
	tab: AgentTabId
}) {
	const more = names.length - MAX_NAMES
	return (
		<div className="flex min-w-0 gap-3">
			<IconTile>
				<Icon className="size-4" />
			</IconTile>
			<div className="min-w-0 flex-1">
				<div className="flex items-baseline justify-between gap-2 leading-7">
					<h3 className="m-0 font-medium">
						{label}{' '}
						<span className="figures font-normal text-muted-foreground">
							{names.length}
						</span>
					</h3>
					<span className="text-[12.5px] text-muted-foreground [&_a:hover]:text-foreground">
						<TabLink agentId={agentId} tab={tab}>
							{names.length > 0 ? 'Gérer' : 'Ajouter'}
						</TabLink>
					</span>
				</div>
				{names.length > 0 ? (
					<ul className="m-0 flex list-none flex-wrap gap-1.5 p-0">
						{names.slice(0, MAX_NAMES).map((name) => (
							<li
								key={name}
								title={name}
								className="max-w-full truncate rounded-sm bg-secondary px-2 py-0.5 text-[12.5px]"
							>
								{name}
							</li>
						))}
						{more > 0 ? (
							<li className="px-1 py-0.5 text-[12.5px] text-muted-foreground">
								+{more}
							</li>
						) : null}
					</ul>
				) : null}
			</div>
		</div>
	)
}

export function AccessCard({ agent }: { agent: TeamAgent }) {
	return (
		<DetailSection title="Compétences et accès">
			<div className="flex flex-col gap-2">
				<AccessRow
					icon={Sparkles}
					label="Compétences"
					names={agent.skills}
					agentId={agent.id}
					tab="skills"
				/>
				<AccessRow
					icon={Plug}
					label="Connecteurs"
					names={agent.connector_grants}
					agentId={agent.id}
					tab="connectors"
				/>
				<AccessRow
					icon={FolderGit2}
					label="Dépôts"
					names={agent.repository_grants}
					agentId={agent.id}
					tab="connectors"
				/>
			</div>
		</DetailSection>
	)
}
