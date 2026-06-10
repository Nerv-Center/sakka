import { resolveCanvas, srand } from '../core/canvas'
import { drawVignette } from '../core/vignette'
import type { TopographicOptions, EffectInstance } from '../types'

type ColorScheme = 'white' | 'green' | 'blue' | 'amber'

function hash(x: number, y: number, seed: number): number {
  const n = Math.sin(x * 127.1 + y * 311.7 + seed) * 43758.5453
  return n - Math.floor(n)
}

function smoothNoise(x: number, y: number, seed: number): number {
  const ix = Math.floor(x), iy = Math.floor(y)
  const fx = x - ix, fy = y - iy
  const sx = fx * fx * (3 - 2 * fx)
  const sy = fy * fy * (3 - 2 * fy)
  return (hash(ix, iy, seed) * (1 - sx) + hash(ix + 1, iy, seed) * sx) * (1 - sy)
    + (hash(ix, iy + 1, seed) * (1 - sx) + hash(ix + 1, iy + 1, seed) * sx) * sy
}

function fbm(x: number, y: number, seed: number): number {
  return smoothNoise(x, y, seed) * 0.5
    + smoothNoise(x * 2, y * 2, seed) * 0.25
    + smoothNoise(x * 4, y * 4, seed) * 0.125
    + smoothNoise(x * 8, y * 8, seed) * 0.0625
}

function getColor(level: number, total: number, scheme: ColorScheme): string {
  const t = level / total
  switch (scheme) {
    case 'green': return `rgba(${30 + t * 50},${70 + t * 80},${30 + t * 30},${0.12 + t * 0.06})`
    case 'blue': return `rgba(${20 + t * 30},${40 + t * 60},${90 + t * 90},${0.1 + t * 0.06})`
    case 'amber': return `rgba(${100 + t * 100},${50 + t * 60},${15 + t * 20},${0.08 + t * 0.06})`
    default: return `rgba(255,255,255,${0.04 + t * 0.06})`
  }
}

export function createTopographic(opts: TopographicOptions): EffectInstance {
  const canvas = resolveCanvas(opts.canvas)
  const ctx = canvas.getContext('2d')!

  let W = 0, H = 0
  let animId = 0
  let seed = Math.random() * 1000
  let speed = opts.speed ?? 3
  let density = opts.density ?? 20
  let colorScheme: ColorScheme = opts.colorScheme ?? 'white'

  function resize() {
    W = window.innerWidth
    H = window.innerHeight
    canvas.width = W
    canvas.height = H
  }

  function render() {
    const t = performance.now() / 1000
    const timeOffset = t * speed * 0.015
    const gridStep = 4
    const gridCols = Math.ceil(W / gridStep) + 1
    const gridRows = Math.ceil(H / gridStep) + 1
    const sx = 3.5 / W, sy = 3.5 / H

    // Compute height grid
    const grid = new Float32Array(gridCols * gridRows)
    for (let gy = 0; gy < gridRows; gy++) {
      for (let gx = 0; gx < gridCols; gx++) {
        grid[gy * gridCols + gx] = fbm(
          gx * gridStep * sx + timeOffset,
          gy * gridStep * sy + timeOffset * 0.6,
          seed,
        )
      }
    }

    ctx.fillStyle = '#0a0a0a'
    ctx.fillRect(0, 0, W, H)

    // Marching squares
    for (let level = 1; level < density; level++) {
      const threshold = level / density
      ctx.strokeStyle = getColor(level, density, colorScheme)
      ctx.lineWidth = level % 5 === 0 ? 1.5 : 0.7
      ctx.beginPath()

      for (let gy = 0; gy < gridRows - 1; gy++) {
        for (let gx = 0; gx < gridCols - 1; gx++) {
          const h00 = grid[gy * gridCols + gx]!
          const h10 = grid[gy * gridCols + gx + 1]!
          const h01 = grid[(gy + 1) * gridCols + gx]!
          const h11 = grid[(gy + 1) * gridCols + gx + 1]!

          const caseIdx = (h00 > threshold ? 1 : 0)
            | (h10 > threshold ? 2 : 0)
            | (h01 > threshold ? 4 : 0)
            | (h11 > threshold ? 8 : 0)

          if (caseIdx === 0 || caseIdx === 15) continue

          const x0 = gx * gridStep, y0 = gy * gridStep
          const x1 = x0 + gridStep, y1 = y0 + gridStep

          const lerp = (a: number, b: number, va: number, vb: number) => {
            const t = (threshold - va) / (vb - va)
            return a + t * (b - a)
          }
          const top = { x: lerp(x0, x1, h00, h10), y: y0 }
          const bottom = { x: lerp(x0, x1, h01, h11), y: y1 }
          const left = { x: x0, y: lerp(y0, y1, h00, h01) }
          const right = { x: x1, y: lerp(y0, y1, h10, h11) }

          const SEGMENTS: Record<number, [{ x: number; y: number }, { x: number; y: number }][]> = {
            1: [[left, top]], 2: [[top, right]], 3: [[left, right]],
            4: [[left, bottom]], 5: [[top, bottom]], 6: [[top, right], [left, bottom]],
            7: [[right, bottom]], 8: [[right, bottom]], 9: [[top, right], [left, bottom]],
            10: [[top, bottom]], 11: [[right, bottom]], 12: [[left, right]],
            13: [[top, right]], 14: [[left, top]],
          }

          const segs = SEGMENTS[caseIdx]
          if (segs) {
            for (const [a, b] of segs) {
              ctx.moveTo(a.x, a.y)
              ctx.lineTo(b.x, b.y)
            }
          }
        }
      }
      ctx.stroke()
    }

    drawVignette(ctx, W, H, 0.7)
    animId = requestAnimationFrame(render)
  }

  resize()
  window.addEventListener('resize', resize)

  return {
    start() { render() },
    destroy() {
      cancelAnimationFrame(animId)
      window.removeEventListener('resize', resize)
    },
    update(newOpts) {
      if ('speed' in newOpts) speed = newOpts.speed as number
      if ('density' in newOpts) density = newOpts.density as number
      if ('colorScheme' in newOpts) colorScheme = newOpts.colorScheme as ColorScheme
      if ('seed' in newOpts) seed = newOpts.seed as number
    },
    resize,
  }
}
