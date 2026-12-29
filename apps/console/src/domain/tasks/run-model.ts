import {
	type Harness,
	hasUsableKey,
	type KeySource,
	type ProviderKind,
} from '#/domain/agent-team/harness'

export interface ModelGroup {
	harness: string
	models: ReadonlyArray<string>
}

/** Les modèles qu'un run peut prendre : ceux des adaptateurs dont le fournisseur a une clé, la mienne ou celle de l'organisation. */
export function runModelGroups(
	harnesses: ReadonlyArray<Harness>,
	keySource: (kind: ProviderKind) => KeySource,
): ReadonlyArray<ModelGroup> {
	return harnesses
		.filter((harness) => hasUsableKey(keySource(harness.provider)))
		.map((harness) => ({ harness: harness.name, models: harness.models }))
}
