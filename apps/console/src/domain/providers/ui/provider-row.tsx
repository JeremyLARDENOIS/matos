import { Check, Ellipsis } from 'lucide-react'
import { Badge } from '#/components/ui/badge'
import { Button } from '#/components/ui/button'
import {
	DropdownMenu,
	DropdownMenuContent,
	DropdownMenuItem,
	DropdownMenuTrigger,
} from '#/components/ui/dropdown-menu'
import { Switch } from '#/components/ui/switch'
import {
	credentialOf,
	formatInstant,
	type Provider,
	pausedUntil,
	providerType,
	SCOPE_NAMES,
} from '#/domain/providers/model'
import { ProviderLogo } from '#/domain/providers/ui/provider-logo'

export type TestState = { ok: true } | { ok: false; message: string }

export interface ProviderActions {
	onToggle: (provider: Provider, enabled: boolean) => void
	onTest: (provider: Provider) => void
	onEdit: (provider: Provider) => void
	onDelete: (provider: Provider) => void
}

interface Props extends ProviderActions {
	provider: Provider
	now: number
	manageable: boolean
	busy: boolean
	test: TestState | undefined
}

export function ProviderRow({
	provider,
	now,
	manageable,
	busy,
	test,
	onToggle,
	onTest,
	onEdit,
	onDelete,
}: Props) {
	const { name, type, scope, enabled, key } = provider
	const paused = pausedUntil(key, now)
	return (
		<li
			aria-label={name}
			className="flex min-h-16 flex-wrap items-center gap-x-3.5 gap-y-2 px-[18px] py-3"
		>
			<span
				aria-hidden="true"
				className="flex size-9 shrink-0 items-center justify-center rounded-md bg-tile squircle"
			>
				<ProviderLogo type={type} className="size-[18px]" />
			</span>
			<div className="min-w-0 flex-1">
				<div className="flex flex-wrap items-center gap-x-2 gap-y-1">
					<span className="min-w-0 truncate text-[14.5px] font-medium">
						{name}
					</span>
					<Badge variant="muted">{SCOPE_NAMES[scope]}</Badge>
					{enabled ? null : <Badge variant="outline">Désactivé</Badge>}
					{paused ? (
						<Badge variant="neutral">
							En pause jusqu'à {formatInstant(paused.toISOString())}
						</Badge>
					) : null}
				</div>
				<p className="m-0 mt-0.5 flex flex-wrap gap-x-1.5 text-[12.5px] text-muted-foreground">
					<span>{providerType(type).name}</span>
					<span aria-hidden="true">·</span>
					<span className="min-w-0 break-all">{credentialOf(provider)}</span>
					<span aria-hidden="true">·</span>
					<span>
						{key.last_used_at
							? `Utilisé le ${formatInstant(key.last_used_at)}`
							: 'Jamais utilisé'}
					</span>
				</p>
				{test?.ok ? (
					<p
						role="status"
						className="m-0 mt-1 flex items-center gap-1.5 text-xs text-signal-success"
					>
						<Check className="size-3.5" aria-hidden="true" />
						Connexion réussie : le fournisseur répond.
					</p>
				) : test ? (
					<p role="alert" className="m-0 mt-1 text-xs text-signal-danger">
						{test.message}
					</p>
				) : null}
			</div>
			{manageable ? (
				<div className="flex items-center gap-2">
					<Switch
						aria-label={`Activer ${name}`}
						checked={enabled}
						disabled={busy}
						onCheckedChange={(value) => onToggle(provider, value)}
					/>
					<DropdownMenu>
						<DropdownMenuTrigger asChild>
							<Button
								variant="ghost"
								size="icon"
								disabled={busy}
								aria-label={`Actions pour ${name}`}
							>
								<Ellipsis aria-hidden="true" />
							</Button>
						</DropdownMenuTrigger>
						<DropdownMenuContent align="end">
							<DropdownMenuItem onSelect={() => onTest(provider)}>
								Tester la connexion
							</DropdownMenuItem>
							<DropdownMenuItem onSelect={() => onEdit(provider)}>
								Modifier
							</DropdownMenuItem>
							<DropdownMenuItem
								variant="destructive"
								onSelect={() => onDelete(provider)}
							>
								Supprimer
							</DropdownMenuItem>
						</DropdownMenuContent>
					</DropdownMenu>
				</div>
			) : null}
		</li>
	)
}
