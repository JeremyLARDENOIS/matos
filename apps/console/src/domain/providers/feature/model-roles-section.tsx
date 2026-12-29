import { useState } from 'react'
import { useNotice } from '#/components/layout/notice'
import { harnessOfModel, hasUsableKey } from '#/domain/agent-team/harness'
import { useHarnesses } from '#/domain/agent-team/hooks/use-harnesses'
import {
	kindSource,
	type ModelChoice,
	type ModelSource,
	providerSource,
} from '#/domain/agent-team/model-choice'
import { useKeySources } from '#/domain/providers/hooks/use-key-sources'
import {
	useModelAssignments,
	useModelCatalog,
	usePutModelAssignments,
} from '#/domain/providers/hooks/use-model-assignments'
import { useProviderList } from '#/domain/providers/hooks/use-provider-list'
import { useOrgProviders } from '#/domain/providers/hooks/use-providers'
import {
	isTokenOnly,
	kindName,
	type ProviderKind,
} from '#/domain/providers/model'
import { modelInputs } from '#/domain/providers/model-inputs'
import {
	accountChoice,
	accountsFor,
	assignmentsOf,
	catalogGroups,
	decodeRef,
	describeAssignmentsError,
	draftOf,
	type FallbackDraft,
	type FallbackRole,
	fallbackDraftOf,
	firstFallback,
	harnessGroups,
	isFallbackRole,
	missingRoles,
	prefillOf,
	ROLE_SPECS,
	type RoleDraft,
	type RoleKey,
	refValue,
	sameFallbacks,
	suggestedDraft,
	withCurrent,
	withFirstFallback,
} from '#/domain/providers/roles'
import { ModelRoles, type RoleRow } from '#/domain/providers/ui/model-roles'

interface Props {
	canManage: boolean
}

export function ModelRolesSection({ canManage }: Props) {
	const query = useModelAssignments()
	const catalog = useModelCatalog(canManage)
	const harnesses = useHarnesses().data?.harnesses ?? []
	const keySource = useKeySources()
	const organization = useOrgProviders().data?.providers
	const { providers, loading: loadingProviders } = useProviderList()
	const put = usePutModelAssignments()
	const [edits, setEdits] = useState<Partial<RoleDraft>>({})
	const [fallbackEdits, setFallbackEdits] = useState<FallbackDraft | null>(null)
	const [saveError, setSaveError] = useState<string | null>(null)
	const [notice, setNotice] = useNotice()

	const usable = (kind: ProviderKind) => hasUsableKey(keySource(kind))
	const shared = (kind: ProviderKind) =>
		organization?.some(
			(group) => group.kind === kind && group.keys.some((key) => key.enabled),
		) ?? false
	const personalOnly = (kind: ProviderKind | undefined) =>
		kind !== undefined &&
		organization !== undefined &&
		keySource(kind).kind === 'personal' &&
		!shared(kind)
	const withoutKey = (kind: ProviderKind | undefined) =>
		kind !== undefined &&
		kind !== 'openai_compatible' &&
		keySource(kind).kind === 'none'
	const tokenOnly = (kind: ProviderKind) =>
		organization !== undefined && isTokenOnly(kind, providers)
	const callable = (kind: ProviderKind) => usable(kind) && !tokenOnly(kind)
	const silent = (catalog.data?.errors ?? []).flatMap(({ key_id }) =>
		key_id ? [key_id] : [],
	)
	const models = (catalog.data?.models ?? []).filter((model) =>
		usable(model.provider),
	)
	const saved = draftOf(query.data?.assignments)
	const suggestions = {
		...suggestedDraft(models.filter((model) => callable(model.provider))),
		embeddings: suggestedDraft(models.filter((model) => shared(model.provider)))
			.embeddings,
	}
	const prefill =
		canManage && query.isSuccess ? prefillOf(saved, suggestions) : {}
	const draft: RoleDraft = { ...saved, ...prefill, ...edits }
	const savedFallbacks = fallbackDraftOf(query.data?.assignments)
	const fallbacks = fallbackEdits ?? savedFallbacks
	const dirty =
		ROLE_SPECS.some(({ key }) => draft[key] !== saved[key]) ||
		!sameFallbacks(fallbacks, savedFallbacks)

	const unusableSource = (kind: ProviderKind): ModelSource => ({
		type: kind,
		name: 'Indisponible',
		detail: `${kindName(kind)}, aucune clé`,
		label: `${kindName(kind)} · indisponible`,
	})

	const goneSource = (kind: ProviderKind): ModelSource => ({
		type: kind,
		name: 'Compte indisponible',
		detail: kindName(kind),
		label: `${kindName(kind)} · compte indisponible`,
	})

	const rows: RoleRow[] = ROLE_SPECS.map((spec) => {
		const value = draft[spec.key]
		const suggested =
			edits[spec.key] === undefined && prefill[spec.key] !== undefined
		const inHarness = spec.capability === 'harness'
		const harness = inHarness ? harnessOfModel(harnesses, value) : undefined
		const ref = inHarness ? null : decodeRef(value)
		const kind = harness?.provider ?? ref?.provider
		const accounts = accountsFor(spec, providers)
		const source = (of: ProviderKind, name?: string) =>
			kindSource(of, inHarness ? providers : accounts, name)
		const offered = inHarness
			? harnessGroups(harnesses, source, usable)
			: catalogGroups(spec, models, accounts, silent)
		const inAccounts = (ref: string) => {
			const { choice, account, candidates, ...found } = accountChoice(
				ref,
				accounts,
			)
			const of = decodeRef(ref)?.provider
			const gone = found.gone && !loadingProviders
			const undecided = candidates > 1
			const missing = () => {
				if (!of || undecided) return undefined
				if (account) return providerSource(account)
				if (gone) return goneSource(of)
				if (tokenOnly(of)) return undefined
				return withoutKey(of) ? unusableSource(of) : source(of)
			}
			return {
				choice,
				account,
				gone,
				candidates,
				source: of && undecided ? kindSource(of, []) : undefined,
				groups: withCurrent(offered, choice, missing()),
			}
		}
		const step = inHarness ? undefined : inAccounts(value)
		const harnessChoice = { model: value, providerKey: harness?.id ?? '' }
		const pinned = ref?.key_id != null
		return {
			spec,
			choice: step?.choice ?? harnessChoice,
			model: value ? (ref?.model ?? value) : null,
			provider: harness?.name ?? (ref ? kindName(ref.provider) : null),
			where: !value
				? null
				: ref?.provider === 'openai_compatible'
					? 'Local'
					: 'Cloud',
			account: step?.account?.name,
			source: step?.source,
			groups:
				step?.groups ??
				withCurrent(
					offered,
					harnessChoice,
					harness &&
						(withoutKey(harness.provider)
							? unusableSource(harness.provider)
							: source(harness.provider, harness.name)),
				),
			fallback: isFallbackRole(spec.key)
				? inAccounts(firstFallback(fallbacks, spec.key))
				: undefined,
			suggested,
			gone: step?.gone,
			candidates: step?.candidates,
			unavailable: !pinned && withoutKey(kind),
			personal: step?.account
				? step.account.scope === 'personal'
				: !pinned && personalOnly(kind),
			tokenOnly: !inHarness && !pinned && kind !== undefined && tokenOnly(kind),
		}
	})

	const save = () => {
		const body = assignmentsOf(draft, fallbackEdits ?? undefined)
		if (!body) return
		setSaveError(null)
		put.mutate(
			{ body },
			{
				onSuccess: () => {
					setEdits({})
					setFallbackEdits(null)
					setNotice('Modèles enregistrés')
				},
				onError: (error) => setSaveError(describeAssignmentsError(error)),
			},
		)
	}

	return (
		<ModelRoles
			rows={rows}
			inputsOf={modelInputs(models)}
			canManage={canManage}
			loading={query.isPending}
			error={query.isError}
			dirty={dirty}
			saving={put.isPending}
			missing={missingRoles(draft).map((spec) => spec.label)}
			saveError={saveError}
			notice={notice}
			onChange={(key: RoleKey, choice: ModelChoice) =>
				setEdits((prev) => ({
					...prev,
					[key]: key === 'executor' ? choice.model : refValue(choice),
				}))
			}
			onFallback={(role: FallbackRole, choice: ModelChoice) =>
				setFallbackEdits(withFirstFallback(fallbacks, role, refValue(choice)))
			}
			onSave={save}
			onReset={() => {
				setEdits({})
				setFallbackEdits(null)
				setSaveError(null)
			}}
			onRetry={() => void query.refetch()}
		/>
	)
}
