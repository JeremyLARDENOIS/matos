import tailwindcss from '@tailwindcss/vite'
import { tanstackStart } from '@tanstack/react-start/plugin/vite'
import viteReact from '@vitejs/plugin-react'
import { defineConfig } from 'vite'

export default defineConfig({
	resolve: { tsconfigPaths: true },
	worker: { format: 'es' },
	plugins: [
		tailwindcss(),
		tanstackStart({
			spa: { enabled: true },
			importProtection: {
				server: { excludeFiles: ['**/src/api/api.client.ts'] },
			},
		}),
		viteReact(),
	],
})
