import { getDocument, type PDFPageProxy, PDFWorker } from 'pdfjs-dist'
import PdfJsWorker from 'pdfjs-dist/build/pdf.worker.min.mjs?worker'

const RESOURCES = import.meta.glob<string>(
	[
		'/node_modules/pdfjs-dist/cmaps/*.bcmap',
		'/node_modules/pdfjs-dist/standard_fonts/*.{pfb,ttf}',
		'/node_modules/pdfjs-dist/wasm/*.{js,wasm}',
	],
	{ query: '?url&no-inline', import: 'default', eager: true },
)

const URLS = new Map(
	Object.entries(RESOURCES).map(([path, url]) => [
		path.slice(path.lastIndexOf('/') + 1),
		url,
	]),
)

/** Polices, tables et décodeurs que pdf.js demande par leur nom, servis par Matos. */
class PackagedResources {
	async fetch({ filename }: { filename: string }): Promise<Uint8Array> {
		const url = URLS.get(filename)
		const response = url ? await fetch(url) : undefined
		if (!response?.ok) throw new Error(`missing PDF resource: ${filename}`)
		return new Uint8Array(await response.arrayBuffer())
	}
}

const MAX_PIXEL_RATIO = 3

export interface PdfDocument {
	pages: number
	/** Hauteur sur largeur de la première page, pour réserver la place des autres. */
	ratio: number
	/** Dessine une page à cette largeur ; la fonction rendue annule le dessin. */
	paint: (
		page: number,
		width: number,
		onPainted: (canvas: HTMLCanvasElement, ratio: number) => void,
	) => () => void
	close: () => void
}

function ratioOf(page: PDFPageProxy): number {
	const { width, height } = page.getViewport({ scale: 1 })
	return height / width
}

export async function openPdf(data: ArrayBuffer): Promise<PdfDocument> {
	const port = new PdfJsWorker()
	const worker = new PDFWorker({ port: port as unknown as null })
	const task = getDocument({
		data,
		worker,
		useWorkerFetch: false,
		BinaryDataFactory: PackagedResources,
	})
	const close = () => {
		void task.destroy().finally(() => {
			worker.destroy()
			port.terminate()
		})
	}
	try {
		const pdf = await task.promise
		return {
			pages: pdf.numPages,
			ratio: ratioOf(await pdf.getPage(1)),
			paint: (number, width, onPainted) => {
				let cancelled = false
				let cancel = () => {}
				const draw = async () => {
					const page = await pdf.getPage(number)
					if (cancelled) return
					const density = Math.min(window.devicePixelRatio, MAX_PIXEL_RATIO)
					const { width: natural } = page.getViewport({ scale: 1 })
					const viewport = page.getViewport({
						scale: (width * density) / natural,
					})
					const canvas = document.createElement('canvas')
					canvas.width = Math.round(viewport.width)
					canvas.height = Math.round(viewport.height)
					const rendering = page.render({ canvas, viewport })
					cancel = () => rendering.cancel()
					await rendering.promise
					onPainted(canvas, ratioOf(page))
				}
				draw().catch((error: unknown) => {
					if (!cancelled) console.error(error)
				})
				return () => {
					cancelled = true
					cancel()
				}
			},
			close,
		}
	} catch (error) {
		close()
		throw error
	}
}
