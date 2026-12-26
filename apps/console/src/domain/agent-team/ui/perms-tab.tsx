import { FormSelect } from '#/components/ui/form-select'
import {
	type AgentForm,
	AUTONOMY_LEVELS,
} from '#/domain/agent-team/agent-config'
import { CTL, FieldRow, Note } from '#/domain/agent-team/ui/field-row'
import { Options } from '#/domain/agent-team/ui/options'
import { DetailSection } from '#/domain/agent-team/ui/panel'
import { Toggle } from '#/domain/agent-team/ui/toggle'

interface Props {
	form: AgentForm
	onChange: (patch: Partial<AgentForm>) => void
	canSetAutonomy: boolean
}

export function PermsTab({ form, onChange, canSetAutonomy }: Props) {
	const level = AUTONOMY_LEVELS.find((item) => item.value === form.autonomy)
	return (
		<>
			{canSetAutonomy ? (
				<DetailSection title="Autonomie" flush>
					<FieldRow
						label="Autonomie"
						hint="Plafond des écritures de l'agent, quelle que soit la tâche"
					>
						<FormSelect
							aria-label="Autonomie"
							className={CTL}
							value={form.autonomy}
							onChange={(event) => onChange({ autonomy: event.target.value })}
						>
							<Options
								values={AUTONOMY_LEVELS.map(({ value, label }) => ({
									value,
									label,
								}))}
							/>
						</FormSelect>
					</FieldRow>
					<Note>
						{level
							? level.hint
							: "Valeur inconnue : l'agent est traité comme autonome."}
					</Note>
				</DetailSection>
			) : null}
			<DetailSection title="Profil de confiance" flush>
				<FieldRow
					label="Profil"
					hint="Collaboration normale : défaut du travail courant"
				>
					<FormSelect
						aria-label="Profil"
						className={CTL}
						value={form.trust}
						onChange={(event) => onChange({ trust: event.target.value })}
					>
						<Options
							values={['Lecture seule', 'Collaboration normale', 'Avancé']}
						/>
					</FormSelect>
				</FieldRow>
				<Note>
					Les permissions avancées restent modifiables par l'extension de
					permissions quand elle est installée.
				</Note>
			</DetailSection>
			<DetailSection title="Permissions" flush>
				<FieldRow
					label="Peut créer des agents"
					hint="Accorde aussi le droit d'assigner des tâches"
				>
					<Toggle
						label="Créer des agents"
						checked={form.pCreate}
						onChange={(pCreate) => onChange({ pCreate })}
					/>
				</FieldRow>
				<FieldRow
					label="Peut créer ou importer des skills"
					hint="Installer, importer, créer et scanner les skills de l'organisation"
				>
					<Toggle
						label="Importer des skills"
						checked={form.pSkills}
						onChange={(pSkills) => onChange({ pSkills })}
					/>
				</FieldRow>
				<FieldRow
					label="Peut assigner des tâches"
					hint="Accordé par une permission explicite de l'organisation"
				>
					<Toggle
						label="Assigner des tâches"
						checked={form.pAssign}
						onChange={(pAssign) => onChange({ pAssign })}
					/>
				</FieldRow>
				<FieldRow
					label="Accès web"
					hint="Lire des pages publiques, 20 par tâche. À éviter avec des connecteurs : une page piégée pourrait faire sortir leurs données"
				>
					<Toggle
						label="Accès web"
						checked={form.webAccess}
						onChange={(webAccess) => onChange({ webAccess })}
					/>
				</FieldRow>
			</DetailSection>
		</>
	)
}
