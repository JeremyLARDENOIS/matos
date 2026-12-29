import type { Harness } from '#/domain/agent-team/harness'
import type { ProviderList } from '#/domain/providers/hooks/use-provider-list'
import {
	kindName,
	type Provider,
	type ProviderKind,
	type ProviderTypeId,
	providerLabel,
	providerType,
	SCOPE_NAMES,
} from '#/domain/providers/model'

export interface ModelChoice {
	model: string
	providerKey: string
}

export interface ModelSource {
	type: ProviderTypeId
	name: string
	detail?: string
	label: string
}

export interface ModelChoiceGroup extends ModelSource {
	providerKey: string
	models: ReadonlyArray<string>
	/** Pourquoi aucun modèle n'est proposé ici. */
	problem?: string
}

export const NO_CHOICE: ModelChoice = { model: '', providerKey: '' }

export const NO_PROVIDER_LABEL = 'Aucun fournisseur choisi'

export function choiceValue({ model, providerKey }: ModelChoice): string {
	return providerKey ? `${providerKey}|${model}` : model
}

export function providerSource(provider: Provider): ModelSource {
	return {
		type: provider.type,
		name: provider.name,
		detail: `${providerType(provider.type).name} · ${SCOPE_NAMES[provider.scope]}`,
		label: providerLabel(provider),
	}
}

export function kindSource(
	kind: ProviderKind,
	providers: ReadonlyArray<Provider>,
	name = kindName(kind),
): ModelSource {
	const serving = providers.filter(
		(provider) => provider.enabled && provider.kind === kind,
	)
	const [only] = serving
	if (only && serving.length === 1) return providerSource(only)
	return {
		type: kind,
		name,
		detail: serving.length > 1 ? `${serving.length} fournisseurs` : undefined,
		label: name,
	}
}

export function modelChoiceGroups(
	harnesses: ReadonlyArray<Harness>,
	providers: ReadonlyArray<Provider>,
): ReadonlyArray<ModelChoiceGroup> {
	return providers
		.filter((provider) => provider.enabled)
		.map((provider) => ({
			...providerSource(provider),
			providerKey: provider.id,
			models: harnesses
				.filter((harness) => harness.provider === provider.kind)
				.flatMap((harness) => harness.models),
		}))
		.filter((group) => group.models.length > 0)
}

export function firstChoice(
	harnesses: ReadonlyArray<Harness>,
	providers: ReadonlyArray<Provider>,
): ModelChoice {
	for (const provider of providers) {
		const harness = harnesses.find((h) => h.provider === provider.kind)
		if (provider.enabled && harness) {
			return { model: harness.default_model, providerKey: provider.id }
		}
	}
	return NO_CHOICE
}

export function currentProviderLabel(
	providerKey: string,
	{ providers, loading }: ProviderList,
): string {
	if (!providerKey) return NO_PROVIDER_LABEL
	const provider = providers.find((candidate) => candidate.id === providerKey)
	if (provider) {
		return provider.enabled
			? providerLabel(provider)
			: `${providerLabel(provider)} · désactivé`
	}
	return loading
		? 'Chargement du fournisseur…'
		: "Fournisseur d'une autre personne, ou supprimé"
}

export function modelLabel(id: string): string {
	return id
		.replace(/(?<=-\d+)-(?=\d+(-|$))/g, '.')
		.replace(/^gpt-/, 'GPT-')
		.split(/(?<!^GPT)-/)
		.map((word) => word.charAt(0).toUpperCase() + word.slice(1))
		.join(' ')
}

export function lacksProvider(
	agent: {
		archived: boolean
		config?: Readonly<Record<string, unknown>> | null | undefined
	},
	providers: ReadonlyArray<Provider>,
): boolean {
	if (agent.archived) return false
	const { providerKey, fallbackProviderKey } = agent.config ?? {}
	if (!providerKey) return true
	return [providerKey, fallbackProviderKey]
		.filter(Boolean)
		.every(
			(key) =>
				providers.find((provider) => provider.id === key)?.enabled === false,
		)
}

export function initialsOf(name: string): string {
	const words = name.match(/[\p{L}\p{N}]+/gu) ?? []
	const letters =
		words.length > 1
			? words.slice(0, 2).map((word) => word.charAt(0))
			: [(words[0] ?? '').slice(0, 2)]
	return letters.join('').toUpperCase()
}

function outerInitialsOf(name: string): string {
	const words = name.match(/[\p{L}\p{N}]+/gu) ?? []
	return initialsOf(
		words.length > 2 ? [words[0], words.at(-1)].join(' ') : name,
	)
}

/** Deux lettres par nom, différentes d'un nom à l'autre. */
export function badgesOf(names: ReadonlyArray<string>): ReadonlyArray<string> {
	const unique = (badges: ReadonlyArray<string>, index: number) =>
		badges.indexOf(badges[index] ?? '') ===
		badges.lastIndexOf(badges[index] ?? '')
	const initials = names.map(initialsOf)
	const mixed = names.map((name, index) =>
		unique(initials, index) ? initialsOf(name) : outerInitialsOf(name),
	)
	return mixed.map((badge, index) =>
		unique(mixed, index) ? badge : `${badge.charAt(0)}${index + 1}`,
	)
}
