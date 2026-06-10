import { resolveCanvas } from '../core/canvas'
import type { GrainOptions, EffectInstance } from '../types'

/**
 * Film grain effect — pure noise overlay on a transparent canvas.
 * Works on any background type (solid, gradient, image).
 *
 * Features: intensity, grain size, animation speed, color mode
 * (mono/chromatic/sepia), vignette, flicker, brightness-aware grain.
 */
export function createGrain(opts: GrainOptions): EffectInstance {
  const canvas = resolveCanvas(opts.canvas)
  const ctx = canvas.getContext('2d', { willReadFrequently: true })!

  let W = 0, H = 0
  let animId = 0
  let frameCount = 0

  // Options with defaults
  let intensity = opts.grain ?? 40
  let grainSize = opts.grainSize ?? 1
  let speed: NonNullable<GrainOptions['speed']> = opts.speed ?? 'normal'
  let colorMode: NonNullable<GrainOptions['colorMode']> = opts.colorMode ?? 'mono'
  let vignette = opts.vignette ?? 0
  let flicker = opts.flicker ?? 0
  let brightnessGrain: NonNullable<GrainOptions['brightnessGrain']> = opts.brightnessGrain ?? 'off'

  const SPEED_MAP: Record<string, number> = { still: 0, slow: 8, normal: 3, fast: 1 }

  function resize() {
    W = window.innerWidth
    H = window.innerHeight
    canvas.width = W
    canvas.height = H
  }

  // ── Grain noise ──

  function applyGrain() {
    if (intensity <= 0) return
    const strength = intensity / 100
    const step = Math.max(1, grainSize)

    // Additive grain — draws visible noise pixels on transparent canvas
    for (let y = 0; y < H; y += step) {
      for (let x = 0; x < W; x += step) {
        let r: number, g: number, b: number
        if (colorMode === 'chromatic') {
          r = Math.random() * 255
          g = Math.random() * 255
          b = Math.random() * 255
        } else if (colorMode === 'sepia') {
          const base = Math.random() * 200
          r = base * 1.1
          g = base * 0.85
          b = base * 0.6
        } else {
          const v = Math.random() * 255
          r = g = b = v
        }
        const alpha = (Math.random() * 0.15 + 0.02) * strength
        ctx.fillStyle = `rgba(${r | 0},${g | 0},${b | 0},${alpha})`
        ctx.fillRect(x, y, step, step)
      }
    }
  }

  // ── Vignette ──

  function applyVignette() {
    if (vignette <= 0) return
    const s = vignette / 100
    const cx = W / 2, cy = H / 2
    const radius = Math.sqrt(cx * cx + cy * cy)
    const grad = ctx.createRadialGradient(cx, cy, radius * 0.3, cx, cy, radius)
    grad.addColorStop(0, 'rgba(0,0,0,0)')
    grad.addColorStop(1, `rgba(0,0,0,${s * 0.8})`)
    ctx.fillStyle = grad
    ctx.fillRect(0, 0, W, H)
  }

  // ── Flicker ──

  function applyFlicker() {
    if (flicker <= 0) return
    const s = flicker / 100
    const f = (Math.random() - 0.5) * s * 0.15
    const c = f > 0 ? 255 : 0
    ctx.fillStyle = `rgba(${c},${c},${c},${Math.abs(f)})`
    ctx.fillRect(0, 0, W, H)
  }

  // ── Brightness-aware grain ──

  function applyBrightnessGrain() {
    if (brightnessGrain === 'off' || intensity <= 0) return
    // Read what's currently underneath by sampling the composite
    // This only has a visible effect when there's content behind the canvas
    // (e.g. an image background). On solid backgrounds it's uniform.
    const imageData = ctx.getImageData(0, 0, W, H)
    const data = imageData.data
    const strength = intensity / 100

    for (let i = 0; i < data.length; i += 4) {
      if (data[i + 3] === 0) continue // skip fully transparent
      const lum = (data[i]! * 0.299 + data[i + 1]! * 0.587 + data[i + 2]! * 0.114) / 255
      let scale: number
      if (brightnessGrain === 'shadows') {
        scale = (1 - lum) * 2
      } else {
        scale = lum * 2
      }
      if (scale < 0.1) continue

      const noise = (Math.random() - 0.5) * 50 * strength * scale
      data[i]! = Math.max(0, Math.min(255, data[i]! + noise))
      data[i + 1]! = Math.max(0, Math.min(255, data[i + 1]! + noise))
      data[i + 2]! = Math.max(0, Math.min(255, data[i + 2]! + noise))
    }
    ctx.putImageData(imageData, 0, 0)
  }

  // ── Render loop ──

  function render() {
    frameCount++
    const interval = SPEED_MAP[speed] ?? 3

    if (speed !== 'still' && interval > 0 && frameCount % interval !== 0) {
      animId = requestAnimationFrame(render)
      return
    }

    // Clear to transparent — grain overlays whatever is underneath
    ctx.clearRect(0, 0, W, H)

    // Apply effects
    applyGrain()
    applyBrightnessGrain()
    applyVignette()
    applyFlicker()

    if (speed === 'still') return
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
      if ('grain' in newOpts) intensity = newOpts.grain as number
      if ('grainSize' in newOpts) grainSize = newOpts.grainSize as number
      if ('speed' in newOpts) speed = newOpts.speed as typeof speed
      if ('colorMode' in newOpts) colorMode = newOpts.colorMode as typeof colorMode
      if ('vignette' in newOpts) vignette = newOpts.vignette as number
      if ('flicker' in newOpts) flicker = newOpts.flicker as number
      if ('brightnessGrain' in newOpts) brightnessGrain = newOpts.brightnessGrain as typeof brightnessGrain
    },
    resize() { resize() },
  }
}
