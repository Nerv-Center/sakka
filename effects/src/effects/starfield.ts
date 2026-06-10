import { resolveCanvas, setupCanvas } from '../core/canvas'
import type { StarfieldOptions, EffectInstance } from '../types'

interface Star {
  x: number; y: number; r: number
  baseAlpha: number
  twinkleSpeed: number; twinkleDepth: number; twinkleOffset: number
  twinkleSpeed2: number; twinkleOffset2: number
  speed: number; color: number[]
  parallaxFactor: number
}

interface ShootingStar {
  x: number; y: number
  vx: number; vy: number
  life: number; decay: number; len: number
}

interface LayerDef {
  count: number; maxR: number; speed: number; color: number[]
}

const LAYER_DEFS_DARK: LayerDef[] = [
  { count: 700, maxR: 0.6, speed: 0.015, color: [255, 255, 255] },      // dust
  { count: 250, maxR: 1.0, speed: 0.025, color: [255, 255, 255] },      // normal
  { count: 80,  maxR: 1.4, speed: 0.04,  color: [190, 210, 255] },      // blue-white
  { count: 20,  maxR: 2.0, speed: 0.05,  color: [220, 230, 255] },      // prominent
]

const LAYER_DEFS_LIGHT: LayerDef[] = [
  { count: 700, maxR: 0.6, speed: 0.015, color: [80, 80, 100] },        // dust
  { count: 250, maxR: 1.0, speed: 0.025, color: [60, 60, 80] },         // normal
  { count: 80,  maxR: 1.4, speed: 0.04,  color: [50, 60, 120] },        // blue-tinted
  { count: 20,  maxR: 2.0, speed: 0.05,  color: [40, 50, 100] },        // prominent
]

const DRIFT_VECTORS: Record<string, { x: number; y: number }> = {
  left:  { x: -1, y: -0.3 },
  right: { x: 1,  y: -0.3 },
  up:    { x: 0,  y: -1 },
  down:  { x: 0,  y: 1 },
}

const SPEED_SCALE: Record<string, number> = {
  slow: 0.5, normal: 1, fast: 2,
}

export function createStarfield(opts: StarfieldOptions): EffectInstance {
  const canvas = resolveCanvas(opts.canvas)
  const ctx = canvas.getContext('2d')!
  const screen = setupCanvas(canvas, opts.maxDpr ?? 1.5)

  let starCount = opts.stars ?? 600
  let drift = opts.drift ?? 'left'
  let speedPreset = opts.speed ?? 'normal'
  let showShooting = opts.shooting ?? true
  let mouseParallax = opts.parallax ?? true
  let invertColors = opts.invertColors ?? false
  const reducedMotion = matchMedia('(prefers-reduced-motion: reduce)').matches

  let stars: Star[] = []
  let shootingStars: ShootingStar[] = []
  let mouseX = 0, mouseY = 0
  let targetMouseX = 0, targetMouseY = 0
  let frame = 0
  let running = false
  let raf = 0

  function initStars() {
    stars = []
    const w = screen.width, h = screen.height
    const scale = starCount / 600
    const layerDefs = invertColors ? LAYER_DEFS_LIGHT : LAYER_DEFS_DARK

    for (const layer of layerDefs) {
      const count = Math.round(layer.count * scale)
      for (let i = 0; i < count; i++) {
        const twinkleStyle = Math.random()
        let twinkleSpeed: number, twinkleDepth: number

        if (twinkleStyle < 0.4) {
          twinkleSpeed = Math.random() * 0.003 + 0.001
          twinkleDepth = Math.random() * 0.15
        } else if (twinkleStyle < 0.75) {
          twinkleSpeed = Math.random() * 0.01 + 0.004
          twinkleDepth = Math.random() * 0.3 + 0.1
        } else if (twinkleStyle < 0.92) {
          twinkleSpeed = Math.random() * 0.025 + 0.01
          twinkleDepth = Math.random() * 0.4 + 0.2
        } else {
          twinkleSpeed = Math.random() * 0.06 + 0.03
          twinkleDepth = Math.random() * 0.5 + 0.4
        }

        stars.push({
          x: Math.random() * (w + 200) - 100,
          y: Math.random() * (h + 200) - 100,
          r: Math.random() * layer.maxR + 0.2,
          baseAlpha: Math.random() * 0.5 + 0.2,
          twinkleSpeed, twinkleDepth,
          twinkleOffset: Math.random() * Math.PI * 2,
          twinkleSpeed2: Math.random() * 0.007 + 0.002,
          twinkleOffset2: Math.random() * Math.PI * 2,
          speed: layer.speed * (0.7 + Math.random() * 0.6),
          color: layer.color,
          parallaxFactor: layer.speed * 15,
        })
      }
    }
  }

  function maybeSpawnShootingStar() {
    if (reducedMotion || !showShooting) return
    if (Math.random() > 0.003) return
    const w = screen.width, h = screen.height
    const angle = Math.random() * 0.4 + 0.3
    shootingStars.push({
      x: Math.random() * w * 0.8,
      y: Math.random() * h * 0.3,
      vx: Math.cos(angle) * (6 + Math.random() * 4),
      vy: Math.sin(angle) * (6 + Math.random() * 4),
      life: 1,
      decay: 0.015 + Math.random() * 0.01,
      len: 40 + Math.random() * 60,
    })
  }

  function draw() {
    if (!running) return
    const w = screen.width, h = screen.height
    const dpr = Math.min(window.devicePixelRatio || 1, opts.maxDpr ?? 1.5)
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0)
    ctx.clearRect(0, 0, w, h)

    mouseX += (targetMouseX - mouseX) * 0.05
    mouseY += (targetMouseY - mouseY) * 0.05

    frame++

    const dv = DRIFT_VECTORS[drift] ?? DRIFT_VECTORS.left!
    const sp = SPEED_SCALE[speedPreset] ?? 1

    for (const s of stars) {
      if (!reducedMotion) {
        s.x += dv.x * s.speed * sp
        s.y += dv.y * s.speed * sp
        if (s.x < -100) s.x = w + 100
        if (s.y < -100) s.y = h + 100
        if (s.x > w + 100) s.x = -100
        if (s.y > h + 100) s.y = -100
      }

      let px = s.x, py = s.y
      if (mouseParallax) {
        px += mouseX * s.parallaxFactor
        py += mouseY * s.parallaxFactor
      }

      let twinkle = 1
      if (!reducedMotion) {
        const wave1 = Math.sin(frame * s.twinkleSpeed + s.twinkleOffset)
        const wave2 = Math.sin(frame * s.twinkleSpeed2 + s.twinkleOffset2)
        twinkle = 1 - s.twinkleDepth * (0.6 * wave1 + 0.4 * wave2 + 1) * 0.5
      }

      ctx.beginPath()
      ctx.arc(px, py, s.r, 0, Math.PI * 2)
      ctx.fillStyle = `rgba(${s.color[0]},${s.color[1]},${s.color[2]},${s.baseAlpha * twinkle})`
      ctx.fill()
    }

    maybeSpawnShootingStar()
    for (let i = shootingStars.length - 1; i >= 0; i--) {
      const ss = shootingStars[i]!
      ss.x += ss.vx
      ss.y += ss.vy
      ss.life -= ss.decay
      if (ss.life <= 0) { shootingStars.splice(i, 1); continue }

      const tailX = ss.x - ss.vx * (ss.len / 6)
      const tailY = ss.y - ss.vy * (ss.len / 6)
      const grad = ctx.createLinearGradient(tailX, tailY, ss.x, ss.y)
      const sc = invertColors ? '60,60,80' : '255,255,255'
      grad.addColorStop(0, `rgba(${sc},0)`)
      grad.addColorStop(1, `rgba(${sc},${ss.life * 0.8})`)
      ctx.beginPath()
      ctx.moveTo(tailX, tailY)
      ctx.lineTo(ss.x, ss.y)
      ctx.strokeStyle = grad
      ctx.lineWidth = 1.5
      ctx.stroke()
    }

    raf = requestAnimationFrame(draw)
  }

  function onMouseMove(e: MouseEvent) {
    const cx = window.innerWidth / 2
    const cy = window.innerHeight / 2
    targetMouseX = (e.clientX - cx) / cx
    targetMouseY = (e.clientY - cy) / cy
  }

  return {
    start() {
      if (running) return
      running = true
      initStars()
      if (mouseParallax) document.addEventListener('mousemove', onMouseMove)
      draw()
    },
    destroy() {
      running = false
      cancelAnimationFrame(raf)
      document.removeEventListener('mousemove', onMouseMove)
      stars = []
      shootingStars = []
      screen.cleanup()
    },
    update(o) {
      if (o.stars != null) starCount = o.stars as number
      if (o.drift != null) drift = o.drift as typeof drift
      if (o.speed != null) speedPreset = o.speed as typeof speedPreset
      if (o.shooting != null) showShooting = o.shooting as boolean
      if (o.parallax != null) mouseParallax = o.parallax as boolean
      if (o.invertColors != null) invertColors = o.invertColors as boolean
      initStars()
    },
    resize() {
      screen.resize()
      initStars()
    },
  }
}
