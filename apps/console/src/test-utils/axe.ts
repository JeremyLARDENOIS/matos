import axe from 'axe-core'
import { expect } from 'vitest'

export async function expectNoAxeViolations(container: Element) {
	const results = await axe.run(container, {
		rules: { 'color-contrast': { enabled: false } },
	})
	const found = results.violations.map(
		(violation) =>
			`${violation.id}: ${violation.nodes
				.map((node) => node.target.join(' '))
				.join(', ')}`,
	)
	expect(found).toEqual([])
}
