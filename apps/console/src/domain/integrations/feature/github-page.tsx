import { ExternalLink, GitBranch } from 'lucide-react'
import { type FormEvent, type ReactNode, useState } from 'react'
import type { Schemas } from '#/api/api.client'
import { InlineAlert } from '#/components/layout/inline-alert'
import { Notice, useNotice } from '#/components/layout/notice'
import { Page } from '#/components/layout/page'
import { PageHeader } from '#/components/layout/page-header'
import { Button } from '#/components/ui/button'
import { Field } from '#/components/ui/field'
import { Input } from '#/components/ui/input'
import { RadioGroup, RadioGroupItem } from '#/components/ui/radio-group'
import { Skeleton } from '#/components/ui/skeleton'
import { PersonalTokenSection } from '#/domain/integrations/feature/personal-token-section'
import { RepositoryAccessSection } from '#/domain/integrations/feature/repository-access-section'
import {
	describeDeleteAppError,
	describeDisconnectError,
	describeInstallError,
	describeManifestError,
	describeMyAuthorizeError,
	describeMyDisconnectError,
} from '#/domain/integrations/github-errors'
import {
	useCreateGithubManifest,
	useDeleteGithubApp,
	useDisconnectGithub,
	useDisconnectMyGithub,
	useGithubInstallUrl,
	useGithubIntegration,
	useMyGithubAuthorizeUrl,
	useMyGithubConnection,
} from '#/domain/integrations/hooks/use-github'
import {
	isValidGithubLogin,
	manifestOwner,
	type OwnerKind,
	postManifest,
} from '#/domain/integrations/manifest'
import { Chip, GithubCard } from '#/domain/integrations/ui/github-card'
import { ConfirmDialog } from '#/domain/routines/ui/confirm-dialog'
import { formatDate as formatInstantDate } from '#/lib/format'
import { cn } from '#/lib/utils'

interface Props {
	/** Message affiché au retour d'une étape réussie sur GitHub. */
	banner?: string | undefined
}

function formatDate(value: string): string {
	const date = new Date(value)
	return Number.isNaN(date.getTime()) ? value : formatInstantDate(date)
}

const APP_ICON = (
	<span
		aria-hidden="true"
		className="squircle grid size-10 shrink-0 place-items-center rounded-lg bg-action text-action-foreground"
	>
		<GitBranch className="size-5" strokeWidth={1.8} />
	</span>
)

function Step({
	index,
	title,
	done,
	disabled = false,
	children,
}: {
	index: number
	title: string
	done: boolean
	disabled?: boolean
	children: ReactNode
}) {
	return (
		<li className="grid gap-2.5">
			<h3 className="m-0 flex items-center gap-2 text-[13px] font-semibold">
				<span
					aria-hidden="true"
					className={cn(
						'grid size-5 place-items-center rounded-full border text-[11px]',
						done && 'border-signal-success bg-signal-success text-white',
					)}
				>
					{done ? '✓' : index}
				</span>
				{`Étape ${index} · ${title}`}
				{done ? (
					<span className="font-normal text-muted-foreground">Terminée</span>
				) : null}
			</h3>
			<div className={cn('grid gap-3', disabled && 'opacity-60')}>
				{children}
			</div>
		</li>
	)
}

function CreateAppForm() {
	const manifest = useCreateGithubManifest()
	const [kind, setKind] = useState<OwnerKind>('organization')
	const [login, setLogin] = useState('')
	const [touched, setTouched] = useState(false)
	const loginError =
		kind === 'organization' && touched && !isValidGithubLogin(login)
			? "Indique le login de l'organisation GitHub (lettres, chiffres, tirets)."
			: undefined

	const submit = (event: FormEvent) => {
		event.preventDefault()
		setTouched(true)
		if (kind === 'organization' && !isValidGithubLogin(login)) return
		manifest.mutate(
			{ body: { owner: manifestOwner(kind, login) } },
			{ onSuccess: (result) => postManifest(result) },
		)
	}

	return (
		<form onSubmit={submit} className="grid max-w-[520px] gap-3" noValidate>
			<p className="m-0 text-muted-foreground">
				Matos crée sur GitHub une application privée dédiée à ton organisation.
				Elle demande le minimum : lire et écrire le code et les pull requests,
				lire les issues et les membres.
			</p>
			<Field label="Propriétaire de l'application" group>
				<RadioGroup
					value={kind}
					onValueChange={(value) => setKind(value as OwnerKind)}
				>
					<RadioGroupItem
						value="organization"
						label="Une organisation GitHub"
						description="Recommandé : l'application appartient à l'organisation qui possède les dépôts."
					/>
					<RadioGroupItem value="user" label="Mon compte GitHub personnel" />
				</RadioGroup>
			</Field>
			{kind === 'organization' ? (
				<Field
					label="Login de l'organisation GitHub"
					hint="Tel qu'il apparaît dans l'URL : github.com/<login>"
					error={loginError}
					required
				>
					<Input
						value={login}
						placeholder="acme-corp"
						autoComplete="off"
						onChange={(event) => setLogin(event.target.value)}
						onBlur={() => setTouched(true)}
					/>
				</Field>
			) : null}
			{manifest.isError ? (
				<InlineAlert tone="danger">
					{describeManifestError(manifest.error)}
				</InlineAlert>
			) : null}
			<div>
				<Button type="submit" disabled={manifest.isPending}>
					{manifest.isPending
						? 'Redirection vers GitHub…'
						: "Créer l'application GitHub"}
				</Button>
			</div>
		</form>
	)
}

function AppSummary({ app }: { app: Schemas.GithubAppResponse }) {
	return (
		<p className="m-0 flex flex-wrap items-center gap-x-2 gap-y-1">
			<span className="font-mono">{app.slug}</span>
			<span className="text-muted-foreground">
				sur {app.owner_login} · créée le {formatDate(app.created_at)}
			</span>
			<a
				href={app.html_url}
				target="_blank"
				rel="noreferrer"
				className="inline-flex items-center gap-1 text-link hover:text-foreground"
			>
				Voir sur GitHub
				<ExternalLink aria-hidden="true" className="size-3.5" />
			</a>
		</p>
	)
}

function initialsOf(login: string | null | undefined): string {
	return (login ?? '').slice(0, 2).toUpperCase() || '?'
}

function MyAccount({ onNotice }: { onNotice: (message: string) => void }) {
	const connection = useMyGithubConnection()
	const authorize = useMyGithubAuthorizeUrl()
	const disconnect = useDisconnectMyGithub()
	const [confirming, setConfirming] = useState(false)

	const connect = () =>
		authorize.mutate(undefined, {
			onSuccess: (result) => window.location.assign(result.url),
		})

	const connected = connection.data?.connected === true

	return (
		<GithubCard
			icon={
				<span
					aria-hidden="true"
					className="grid size-10 shrink-0 place-items-center rounded-full bg-secondary text-[13px] font-semibold"
				>
					{initialsOf(connection.data?.login)}
				</span>
			}
			title="Ton identité GitHub"
			subtitle="Les PR ouvertes pour toi portent ton nom"
			state={
				connection.data
					? connected
						? { tone: 'active', label: 'Liée' }
						: { tone: 'off', label: 'Non liée' }
					: undefined
			}
		>
			{connection.isPending ? (
				<output>
					<span className="sr-only">Chargement…</span>
					<Skeleton className="h-10 rounded-lg" />
				</output>
			) : connection.isError ? (
				<div className="grid justify-items-start gap-2">
					<InlineAlert tone="danger" className="w-full">
						Impossible de lire l'état de ton compte GitHub.
					</InlineAlert>
					<Button variant="outline" onClick={() => void connection.refetch()}>
						Réessayer
					</Button>
				</div>
			) : connected ? (
				<div className="grid justify-items-start gap-3">
					<p className="m-0">
						Lié à{' '}
						<span className="font-mono text-[13px]">
							@{connection.data.login}
						</span>
						{connection.data.connected_at ? (
							<span className="text-muted-foreground">
								{' '}
								· depuis le {formatDate(connection.data.connected_at)}
							</span>
						) : null}
					</p>
					<Button
						variant="secondary"
						className="squircle h-8 rounded-sm"
						disabled={disconnect.isPending}
						onClick={() => setConfirming(true)}
					>
						Déconnecter
					</Button>
				</div>
			) : (
				<div className="grid justify-items-start gap-3">
					<p className="m-0 text-muted-foreground">
						Les pull requests et les pushes des agents seront faits en ton nom
						sur GitHub.
					</p>
					{authorize.isError ? (
						<InlineAlert tone="danger" className="w-full">
							{describeMyAuthorizeError(authorize.error)}
						</InlineAlert>
					) : null}
					<Button
						className="squircle h-8 rounded-sm"
						onClick={connect}
						disabled={authorize.isPending}
					>
						{authorize.isPending
							? 'Redirection vers GitHub…'
							: 'Connecter mon compte GitHub'}
					</Button>
				</div>
			)}
			{connection.data ? (
				<PersonalTokenSection
					token={connection.data.personal_token ?? null}
					onNotice={onNotice}
				/>
			) : null}
			<ConfirmDialog
				open={confirming}
				title="Déconnecter ton compte GitHub ?"
				description="Les pull requests et les pushes des agents ne seront plus faits en ton nom : l'application GitHub de l'organisation les remplace."
				confirmLabel="Déconnecter"
				onOpenChange={setConfirming}
				onConfirm={() => {
					disconnect.mutate(undefined, {
						onSuccess: () => onNotice('Compte GitHub déconnecté'),
						onError: () => onNotice(describeMyDisconnectError()),
					})
					setConfirming(false)
				}}
			/>
		</GithubCard>
	)
}

export function GithubPage({ banner }: Props) {
	const [notice, setNotice] = useNotice()
	const integration = useGithubIntegration()
	const installed = Boolean(
		integration.data?.app && integration.data.installation,
	)
	return (
		<Page>
			<PageHeader
				title="GitHub"
				description="Les dépôts que Matos peut lire, et ce que chaque agent a le droit d'y faire."
			/>
			<Notice message={notice} />
			{banner ? (
				<InlineAlert tone="success" className="mb-3">
					{banner}
				</InlineAlert>
			) : null}
			<div className="grid grid-cols-[repeat(auto-fit,minmax(min(100%,300px),1fr))] items-start gap-3.5">
				<OrganizationGithub onNotice={setNotice} />
				<MyAccount onNotice={setNotice} />
			</div>
			{installed ? <RepositoryAccessSection /> : null}
		</Page>
	)
}

const CARD_TITLE = 'Application GitHub'

function OrganizationGithub({
	onNotice: setNotice,
}: {
	onNotice: (message: string) => void
}) {
	const integration = useGithubIntegration()
	const install = useGithubInstallUrl()
	const disconnect = useDisconnectGithub()
	const deleteApp = useDeleteGithubApp()
	const [confirm, setConfirm] = useState<'disconnect' | 'delete' | null>(null)

	if (integration.isPending) {
		return (
			<GithubCard icon={APP_ICON} title={CARD_TITLE}>
				<output>
					<span className="sr-only">Chargement…</span>
					<Skeleton className="h-16 rounded-lg" />
				</output>
			</GithubCard>
		)
	}

	if (integration.isError) {
		return (
			<GithubCard icon={APP_ICON} title={CARD_TITLE}>
				<div className="grid justify-items-start gap-2">
					<InlineAlert tone="danger" className="w-full">
						Impossible de lire l'état de l'intégration GitHub.
					</InlineAlert>
					<Button variant="outline" onClick={() => void integration.refetch()}>
						Réessayer
					</Button>
				</div>
			</GithubCard>
		)
	}

	const app = integration.data.app ?? null
	const installation = integration.data.installation ?? null

	const goInstall = () =>
		install.mutate(undefined, {
			onSuccess: (result) => window.location.assign(result.url),
		})

	const runConfirmed = () => {
		if (confirm === 'disconnect') {
			disconnect.mutate(undefined, {
				onSuccess: () => setNotice('GitHub déconnecté'),
				onError: (error) => setNotice(describeDisconnectError(error)),
			})
		}
		if (confirm === 'delete') {
			deleteApp.mutate(undefined, {
				onSuccess: () =>
					setNotice(
						'Application oubliée par Matos. Supprime-la aussi sur GitHub.',
					),
				onError: (error) => setNotice(describeDeleteAppError(error)),
			})
		}
		setConfirm(null)
	}

	const dialog = (
		<ConfirmDialog
			open={confirm !== null}
			title={
				confirm === 'delete'
					? "Oublier l'application GitHub ?"
					: 'Déconnecter GitHub ?'
			}
			description={
				confirm === 'delete'
					? "Matos oublie l'application et son installation. L'application reste sur GitHub : supprime-la depuis sa page GitHub."
					: "Les agents ne pourront plus travailler sur les dépôts. Les exécutions en cours gardent l'accès qu'elles ont déjà."
			}
			confirmLabel={confirm === 'delete' ? 'Oublier' : 'Déconnecter'}
			onOpenChange={(open) => {
				if (!open) setConfirm(null)
			}}
			onConfirm={runConfirmed}
		/>
	)

	if (installation && app) {
		return (
			<GithubCard
				icon={APP_ICON}
				title={CARD_TITLE}
				subtitle={`Installée sur ${installation.account_login}`}
				state={{ tone: 'active', label: 'Active' }}
			>
				<div className="flex flex-wrap items-center gap-1.5">
					<Chip>{installation.account_login}</Chip>
					<span className="text-[12.5px] text-muted-foreground">
						connectée par {installation.connected_by} le{' '}
						{formatDate(installation.connected_at)}
					</span>
				</div>
				<div className="flex flex-wrap gap-2">
					<Button
						asChild
						variant="secondary"
						className="squircle h-8 rounded-sm"
					>
						<a href={app.html_url} target="_blank" rel="noreferrer">
							Gérer sur GitHub
							<ExternalLink aria-hidden="true" className="size-3.5" />
						</a>
					</Button>
					<Button
						variant="ghost"
						className="squircle h-8 rounded-sm"
						disabled={disconnect.isPending}
						onClick={() => setConfirm('disconnect')}
					>
						Déconnecter
					</Button>
				</div>
				{dialog}
			</GithubCard>
		)
	}

	return (
		<GithubCard
			icon={APP_ICON}
			title={CARD_TITLE}
			subtitle={
				app
					? `Créée sur ${app.owner_login}, pas encore installée`
					: 'Pas encore créée'
			}
			state={
				app
					? { tone: 'pending', label: 'À installer' }
					: { tone: 'off', label: 'Non configurée' }
			}
		>
			<ol className="m-0 grid list-none gap-5 p-0">
				<Step index={1} title="Créer l'application GitHub" done={app !== null}>
					{app ? (
						<div className="grid justify-items-start gap-2">
							<AppSummary app={app} />
							<Button
								size="sm"
								variant="ghost"
								disabled={deleteApp.isPending}
								onClick={() => setConfirm('delete')}
							>
								Oublier cette application
							</Button>
						</div>
					) : (
						<CreateAppForm />
					)}
				</Step>
				<Step
					index={2}
					title="Installer sur GitHub"
					done={false}
					disabled={!app}
				>
					<p className="m-0 text-muted-foreground">
						Choisis sur GitHub les dépôts auxquels l'application a accès. Tu
						reviendras ici automatiquement.
					</p>
					{install.isError ? (
						<InlineAlert tone="danger">
							{describeInstallError(install.error)}
						</InlineAlert>
					) : null}
					<div>
						<Button
							className="squircle h-8 rounded-sm"
							onClick={goInstall}
							disabled={!app || install.isPending}
						>
							{install.isPending
								? 'Redirection vers GitHub…'
								: 'Installer sur GitHub'}
						</Button>
					</div>
				</Step>
			</ol>
			{dialog}
		</GithubCard>
	)
}
