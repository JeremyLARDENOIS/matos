import type { Schemas } from '#/api/api.client'
import type { ProviderKind } from '#/domain/providers/model'

export type ModelInput = 'audio' | 'image' | 'pdf'

export const INPUT_NAMES: Readonly<Record<ModelInput, string>> = {
	audio: 'Audio',
	image: 'Image',
	pdf: 'PDF',
}

/** Ce qu'un modèle lit en plus du texte. */
export type InputsOf = (
	kind: ProviderKind,
	model: string,
) => ReadonlyArray<ModelInput>

/** Un modèle dont le fournisseur n'annonce rien n'a aucune étiquette : on ne devine pas. */
export function modelInputs(
	models: ReadonlyArray<Schemas.ModelResponse>,
): InputsOf {
	const known = new Map(
		models.map(({ provider, id, capabilities }) => [
			`${provider}|${id}`,
			[
				...(capabilities.transcription ? (['audio'] as const) : []),
				...(capabilities.image_input ? (['image'] as const) : []),
				...(capabilities.pdf_input ? (['pdf'] as const) : []),
			],
		]),
	)
	return (kind, model) => known.get(`${kind}|${model}`) ?? []
}
