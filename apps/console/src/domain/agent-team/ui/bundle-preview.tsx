import type { ReactNode } from 'react'
import type { AgentBundle } from '#/domain/agent-team/agent-bundle'
import { parseConfig } from '#/domain/agent-team/agent-config'
import { modelLabel } from '#/domain/agent-team/model-choice'

interface Props {
	bundle: AgentBundle
	nameTaken: boolean
}

const TEXT =
	'm-0 max-h-52 overflow-auto rounded-md border bg-background px-3 py-2 font-sans text-[12.5px] leading-normal break-words whitespace-pre-wrap'

function Line({ label, children }: { label: string; children: ReactNode }) {
	return (
		<div className="grid grid-cols-[6.5rem_minmax(0,1fr)] gap-3 py-1">
			<dt className="text-muted-foreground">{label}</dt>
			<dd className="m-0 break-words">{children}</dd>
		</div>
	)
}

function Reading({ title, text }: { title: string; text: string }) {
	return (
		<details className="group">
			<summary className="cursor-pointer rounded-sm py-1 font-medium focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring">
				{title}
			</summary>
			<pre className={TEXT}>{text.trim() || 'Vide'}</pre>
		</details>
	)
}

export function BundlePreview({ bundle, nameTaken }: Props) {
	const { agent } = bundle
	const role = agent.role ?? ''
	const model = agent.model ?? ''
	const config = parseConfig({ role, model, config: agent.settings ?? {} })
	const skills = bundle.skills ?? []
	const connectors = bundle.connectors ?? []
	const repositories = bundle.repositories ?? []
	return (
		<div className="grid gap-4 text-[13px]">
			<dl className="m-0">
				{role ? <Line label="Rôle">{role}</Line> : null}
				<Line label="Modèle">{model ? modelLabel(model) : 'Aucun'}</Line>
				<Line label="Accès web">{config.webAccess ? 'Oui' : 'Non'}</Line>
				<Line label="Délégation">{config.canDeleg ? 'Oui' : 'Non'}</Line>
			</dl>
			<section aria-labelledby="bundle-content">
				<h3 id="bundle-content" className="m-0 mb-1 text-[13px] font-semibold">
					À lire avant d'importer
				</h3>
				<Reading title="Instructions" text={agent.instructions ?? ''} />
				{skills.map((skill) => (
					<Reading
						key={skill.slug}
						title={`Compétence : ${skill.name}`}
						text={skill.content ?? ''}
					/>
				))}
			</section>
			<section aria-labelledby="bundle-after">
				<h3 id="bundle-after" className="m-0 mb-1 text-[13px] font-semibold">
					Après l'import
				</h3>
				<ul className="m-0 grid list-disc gap-1 pl-5">
					{nameTaken ? (
						<li>
							Ce nom est déjà pris : une copie numérotée est ajoutée, l'agent
							existant ne change pas.
						</li>
					) : null}
					<li>L'agent arrive en pause.</li>
					<li>Tu choisis son fournisseur.</li>
					<li>
						{config.autonomy === 'read_only'
							? "Il lit et rapporte : il n'écrit rien."
							: 'Chaque écriture attend ton approbation.'}
					</li>
					{connectors.length > 0 ? (
						<li>Connecteurs à lui donner : {connectors.join(', ')}.</li>
					) : null}
					{repositories.length > 0 ? (
						<li>Dépôts à lui donner : {repositories.join(', ')}.</li>
					) : null}
				</ul>
			</section>
		</div>
	)
}
