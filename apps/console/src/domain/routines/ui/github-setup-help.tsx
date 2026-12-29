interface Props {
	webhookUrl: string
}

/** Marche à suivre pour une App installée avant que Matos ne s'abonne aux événements. */
export function GithubSetupHelp({ webhookUrl }: Props) {
	return (
		<details className="border-t px-3 py-2 text-[12.5px]">
			<summary className="cursor-pointer text-muted-foreground">
				Rien ne se lance ? Régler l'App GitHub
			</summary>
			<p className="mt-2 mb-1 text-muted-foreground">
				Une App créée par Matos avant les déclencheurs GitHub ne reçoit pas
				encore les événements. Dans les réglages de l'App, sur GitHub :
			</p>
			<ol className="m-0 grid gap-1 pl-5 text-muted-foreground">
				<li>
					Webhook : coche « Active » et mets l'URL{' '}
					<code className="font-mono text-[11.5px] text-foreground [overflow-wrap:anywhere]">
						{webhookUrl}
					</code>
					. Si l'App n'a pas de secret, utilise celui du serveur (
					<code className="font-mono text-[11.5px]">GITHUB_WEBHOOK_SECRET</code>
					).
				</li>
				<li>Permissions : Issues et Pull requests en lecture et écriture.</li>
				<li>Événements : Issues, Issue comment et Pull request.</li>
				<li>
					Accepte les nouvelles permissions sur l'installation de
					l'organisation.
				</li>
			</ol>
		</details>
	)
}
