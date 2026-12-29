import type { LucideIcon } from 'lucide-react'
import { KeyRound, LogOut, Monitor, Moon, Sun } from 'lucide-react'
import {
	DropdownMenu,
	DropdownMenuContent,
	DropdownMenuItem,
	DropdownMenuLabel,
	DropdownMenuRadioGroup,
	DropdownMenuRadioItem,
	DropdownMenuSeparator,
	DropdownMenuTrigger,
} from '#/components/ui/dropdown-menu'
import { UserBadge } from '#/domain/identity/ui/user-badge'
import { parseThemePreference, type ThemePreference } from '#/lib/theme'
import { cn } from '#/lib/utils'

const THEMES: ReadonlyArray<{
	value: ThemePreference
	label: string
	icon: LucideIcon
}> = [
	{ value: 'light', label: 'Clair', icon: Sun },
	{ value: 'dark', label: 'Sombre', icon: Moon },
	{ value: 'system', label: 'Comme le système', icon: Monitor },
]

interface Props {
	displayName: string
	email?: string
	organizationName: string
	/** Rôle affiché sous le nom, par exemple « Admin ». */
	roleLabel?: string
	compact?: boolean
	theme: ThemePreference
	onThemeChange: (theme: ThemePreference) => void
	/** Absent sans connexion : il n'y a pas de session à fermer. */
	onSignOut?: () => void
	onOpenProviderKeys?: () => void
}

export function initials(name: string): string {
	const parts = name.trim().split(/\s+/).filter(Boolean)
	const letters =
		parts.length > 1
			? `${parts[0][0]}${parts[parts.length - 1][0]}`
			: (parts[0] ?? '?').slice(0, 2)
	return letters.toUpperCase()
}

export function UserMenu({
	displayName,
	email,
	organizationName,
	roleLabel,
	compact = false,
	theme,
	onThemeChange,
	onSignOut,
	onOpenProviderKeys,
}: Props) {
	const subtitle = [roleLabel, organizationName].filter(Boolean).join(' · ')
	return (
		<DropdownMenu>
			<DropdownMenuTrigger
				aria-label={`Compte de ${displayName}`}
				title={compact ? displayName : undefined}
				className={cn(
					'flex min-w-0 items-center gap-2.5 rounded-lg text-left transition-colors duration-150 data-[state=open]:bg-rail-accent/60',
					'focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring',
					compact ? 'justify-center' : 'flex-1',
				)}
			>
				<span
					aria-hidden="true"
					className="grid size-8 shrink-0 place-items-center rounded-full bg-rail-accent text-xs font-semibold text-foreground"
				>
					{initials(displayName)}
				</span>
				{compact ? null : (
					<span className="min-w-0 flex-1">
						<span className="block truncate text-[13px] font-semibold text-foreground">
							{displayName}
						</span>
						{subtitle ? (
							<span className="block truncate text-xs text-muted-foreground">
								{subtitle}
							</span>
						) : null}
					</span>
				)}
			</DropdownMenuTrigger>
			<DropdownMenuContent
				side={compact ? 'right' : 'top'}
				align={compact ? 'end' : 'start'}
				className="w-64"
			>
				<DropdownMenuLabel>
					<UserBadge
						displayName={displayName}
						email={email}
						organizationName={organizationName}
					/>
				</DropdownMenuLabel>
				<DropdownMenuSeparator />
				<DropdownMenuLabel className="pb-1 text-xs font-normal text-muted-foreground">
					Thème
				</DropdownMenuLabel>
				<DropdownMenuRadioGroup
					value={theme}
					onValueChange={(value) => onThemeChange(parseThemePreference(value))}
				>
					{THEMES.map(({ value, label, icon: Icon }) => (
						<DropdownMenuRadioItem key={value} value={value}>
							<Icon aria-hidden="true" />
							{label}
						</DropdownMenuRadioItem>
					))}
				</DropdownMenuRadioGroup>
				{onOpenProviderKeys ? (
					<>
						<DropdownMenuSeparator />
						<DropdownMenuItem onSelect={onOpenProviderKeys}>
							<KeyRound aria-hidden="true" />
							Mes clés LLM
						</DropdownMenuItem>
					</>
				) : null}
				{onSignOut ? (
					<>
						<DropdownMenuSeparator />
						<DropdownMenuItem onSelect={onSignOut}>
							<LogOut aria-hidden="true" />
							Se déconnecter
						</DropdownMenuItem>
					</>
				) : null}
			</DropdownMenuContent>
		</DropdownMenu>
	)
}
