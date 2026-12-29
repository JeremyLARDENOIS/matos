import { render, screen } from '@testing-library/react'
import { describe, expect, it } from 'vitest'
import { crabPixels, PixelCrab } from '#/components/brand/pixel-crab'

describe('PixelCrab', () => {
	it('is an image named after the agent when it has a label', () => {
		render(<PixelCrab hue={120} label="Bernard" />)

		expect(screen.getByRole('img', { name: 'Bernard' })).toBeTruthy()
	})

	it('is hidden from assistive technologies without a label', () => {
		const { container } = render(<PixelCrab hue={120} />)

		expect(container.querySelector('svg')?.getAttribute('aria-hidden')).toBe(
			'true',
		)
	})

	it('scales the 20 by 19 grid', () => {
		const { container } = render(<PixelCrab hue={120} scale={3} />)
		const svg = container.querySelector('svg')

		expect(svg?.getAttribute('width')).toBe('60')
		expect(svg?.getAttribute('height')).toBe('57')
	})

	it('derives the shell colour from the hue', () => {
		const fills = new Set(crabPixels(42).map((pixel) => pixel.fill))

		expect(fills.has('hsl(42 72% 66%)')).toBe(true)
		expect(fills.has('hsl(242 70% 76%)')).toBe(true)
	})

	it('adds the accessory pixels on top of the body', () => {
		const body = crabPixels(42)
		const hat = crabPixels(42, 'hat')

		expect(hat.length).toBe(body.length + 18)
		expect(hat.some((pixel) => pixel.y < 5)).toBe(true)
		expect(body.some((pixel) => pixel.y < 5)).toBe(false)
	})

	it('draws an accessory over the body it covers', () => {
		const paper = crabPixels(7, 'paper')

		expect(paper.find((p) => p.x === 15 && p.y === 12)?.fill).toBe(
			'var(--crab-paper)',
		)
	})

	it('keeps one pixel per cell', () => {
		for (const gear of ['none', 'hat', 'paper', 'clock', 'badge'] as const) {
			const cells = crabPixels(7, gear).map((p) => `${p.x}-${p.y}`)
			expect(new Set(cells).size).toBe(cells.length)
		}
	})
})
