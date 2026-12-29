import { execFileSync } from 'node:child_process'
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs'

const IDEMPOTENCY_HEADER = 'Idempotency-Key'
const source = process.env.API_SPEC ?? '../../openapi/matos.json'
const spec = JSON.parse(readFileSync(source, 'utf8'))

for (const item of Object.values(spec.paths)) {
	for (const operation of Object.values(item)) {
		if (!operation?.parameters) continue
		operation.parameters = operation.parameters.filter(
			(parameter) =>
				!(parameter.in === 'header' && parameter.name === IDEMPOTENCY_HEADER),
		)
		if (operation.parameters.length === 0) delete operation.parameters
	}
}

mkdirSync('node_modules/.cache', { recursive: true })
const input = 'node_modules/.cache/openapi.console.json'
writeFileSync(input, JSON.stringify(spec))
execFileSync(
	'typed-openapi',
	[input, '-o', 'src/api/api.client.ts', '--tanstack=api.tanstack.ts'],
	{ stdio: 'inherit' },
)
