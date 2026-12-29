import { useQueryClient } from '@tanstack/react-query'
import { type ErrorComponentProps, useRouter } from '@tanstack/react-router'
import { Page } from '#/components/layout/page'
import { SectionTitle } from '#/components/layout/section-title'
import { Button } from '#/components/ui/button'

export function PageError({ error }: ErrorComponentProps) {
	const router = useRouter()
	const client = useQueryClient()

	const retry = () => {
		client.removeQueries({ type: 'inactive' })
		void router.invalidate()
	}

	return (
		<Page>
			<div role="alert">
				<SectionTitle
					title="Page indisponible"
					description="Un problème a empêché son affichage."
				/>
				{error instanceof Error ? (
					<p className="m-0 font-mono text-xs break-words text-muted-foreground">
						{error.message}
					</p>
				) : null}
			</div>
			<div className="mt-5 flex gap-2">
				<Button onClick={retry}>Réessayer</Button>
				<Button asChild variant="outline">
					<a href="/">Revenir à l'accueil</a>
				</Button>
			</div>
		</Page>
	)
}
