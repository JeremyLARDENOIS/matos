import { useEffect, useMemo, useState } from 'react'
import {
	isLoaded,
	type Language,
	languageOf,
	loadLanguage,
	tokensOf,
} from '#/lib/highlight'

export function HighlightedCode({
	code,
	lang,
}: {
	code: string
	lang: string | undefined
}) {
	const language = languageOf(lang)
	const [loaded, setLoaded] = useState<Language | null>(null)
	const ready = language !== null && (loaded === language || isLoaded(language))

	useEffect(() => {
		if (!language || ready) return
		let active = true
		loadLanguage(language).then(
			() => {
				if (active) setLoaded(language)
			},
			() => {},
		)
		return () => {
			active = false
		}
	}, [language, ready])

	const tokens = useMemo(
		() => (language && ready ? tokensOf(code, language) : null),
		[code, language, ready],
	)
	if (!tokens) return <code>{code}</code>
	return (
		<code>
			{tokens.map((token) =>
				token.style ? (
					<span key={token.offset} className="code-token" style={token.style}>
						{token.text}
					</span>
				) : (
					token.text
				),
			)}
		</code>
	)
}
