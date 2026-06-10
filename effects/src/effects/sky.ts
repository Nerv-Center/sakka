import { resolveCanvas, setupCanvas, srand } from '../core/canvas'
import type { SkyOptions, EffectInstance } from '../types'

// ---------------------------------------------------------------------------
// Internal types
// ---------------------------------------------------------------------------

interface Palette {
  sky: string[]
  cloud: [number, number, number]
  shadow: [number, number, number]
  ship: [number, number, number]
  castle: [number, number, number]
  sun: { color: string; glow: string; x: number; y: number; r: number }
}

interface CloudStamp {
  canvas: HTMLCanvasElement
  aspect: number
  kind: 'standard' | 'long' | 'tiny'
}

interface Cloud {
  x: number
  y: number
  w: number
  depth: number
  stamp: number
  speed: number
  alpha: number
  flipX: boolean
}

interface FloorPuff {
  x: number
  y: number
  rx: number
  ry: number
  layer: number
  speed: number
  alpha: number
  isHighlight: boolean
}

interface Ship {
  x: number
  y: number
  scale: number
  depth: number
  speed: number
  bob: number
  bobSpeed: number
  type: 'zeppelin' | 'galleon'
}

interface Star {
  x: number
  y: number
  r: number
  tw: number
  spd: number
}

type EntityKind = 'cloud' | 'ship' | 'castle'
interface Entity {
  kind: EntityKind
  d?: Cloud | Ship
  depth: number
}

// ---------------------------------------------------------------------------
// Palettes
// ---------------------------------------------------------------------------

const PALETTES: Record<string, Palette> = {
  day: {
    sky: ['#0a4d8c', '#1976b5', '#3a9ad4', '#6db8e0', '#9ad0eb', '#c4e0f0'],
    cloud: [255, 255, 255], shadow: [160, 185, 215],
    ship: [30, 40, 60], castle: [35, 50, 70],
    sun: { color: '#fff8d6', glow: 'rgba(255,248,200,0.18)', x: 0.78, y: 0.13, r: 28 },
  },
  sunset: {
    sky: ['#12082a', '#3a1858', '#8c2848', '#c84838', '#e87830', '#f0c060'],
    cloud: [255, 165, 100], shadow: [170, 65, 45],
    ship: [22, 12, 30], castle: [30, 18, 40],
    sun: { color: '#ff8844', glow: 'rgba(255,136,68,0.24)', x: 0.5, y: 0.74, r: 38 },
  },
  night: {
    sky: ['#020818', '#061220', '#0c1e38', '#122848', '#162e50', '#1a3458'],
    cloud: [30, 50, 90], shadow: [12, 22, 50],
    ship: [6, 10, 24], castle: [10, 16, 35],
    sun: { color: '#e8e8f0', glow: 'rgba(200,210,240,0.12)', x: 0.8, y: 0.11, r: 22 },
  },
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

function rgba(r: number, g: number, b: number, a: number): string {
  return `rgba(${r},${g},${b},${a})`
}

/** Map local clock hour to a palette name. */
function autoTimeOfDay(): 'day' | 'sunset' | 'night' {
  const h = new Date().getHours()
  const m = new Date().getMinutes()
  const t = h + m / 60
  if (t >= 6 && t < 17) return 'day'
  if (t >= 17 && t < 19.5) return 'sunset'
  return 'night'
}

// ---------------------------------------------------------------------------
// Cloud stamp generation
// ---------------------------------------------------------------------------

const STAMP_SIZE = 256

function generateStamps(): CloudStamp[] {
  const rng = srand(7777)
  const stamps: CloudStamp[] = []

  function makeStamp(kind: 'standard' | 'long' | 'tiny'): void {
    const isLong = kind === 'long'
    const isTiny = kind === 'tiny'
    const sw = STAMP_SIZE
    const sh = isTiny
      ? STAMP_SIZE * (0.5 + rng() * 0.1)
      : isLong
        ? STAMP_SIZE * (0.35 + rng() * 0.08)
        : STAMP_SIZE * (0.6 + rng() * 0.15)

    const cvs = document.createElement('canvas')
    cvs.width = sw
    cvs.height = sh
    const c = cvs.getContext('2d')!
    const circles: { x: number; y: number; r: number }[] = []

    if (isTiny) {
      const count = 2 + Math.floor(rng() * 2)
      for (let i = 0; i < count; i++) {
        const t = (i + 0.5) / count
        circles.push({
          x: sw * (0.25 + t * 0.5),
          y: sh * (0.45 + (rng() - 0.5) * 0.1),
          r: sw * (0.12 + rng() * 0.08),
        })
      }
    } else {
      // Dome bumps
      const domeCount = isLong ? (5 + Math.floor(rng() * 4)) : (3 + Math.floor(rng() * 3))
      const spreadX = isLong ? 0.85 : 0.7
      const startX = isLong ? 0.08 : 0.15

      for (let i = 0; i < domeCount; i++) {
        const t = (i + 0.5) / domeCount
        const x = sw * (startX + t * spreadX)
        const heightCurve = 1 - Math.pow((t - 0.5) * 2, 2)
        const baseR = isLong ? (sw * 0.07 + rng() * sw * 0.04) : (sw * 0.12 + rng() * sw * 0.06)
        const r = baseR * (0.8 + heightCurve * 0.3)
        const domeHeight = isLong ? 0.12 : 0.2
        const y = sh * 0.52 - heightCurve * sh * domeHeight - rng() * sh * 0.03
        circles.push({ x, y, r })
        // Sub-bumps
        const subCount = isLong ? (1 + Math.floor(rng() * 2)) : (2 + Math.floor(rng() * 2))
        for (let j = 0; j < subCount; j++) {
          const a = (rng() - 0.5) * Math.PI
          const d = r * (0.2 + rng() * 0.3)
          circles.push({
            x: x + Math.cos(a) * d,
            y: y + Math.sin(a) * d * 0.6,
            r: r * (0.45 + rng() * 0.35),
          })
        }
      }

      // Body fill
      const bodyCount = isLong ? 14 : 10
      for (let i = 0; i < bodyCount; i++) {
        circles.push({
          x: sw * (0.15 + rng() * 0.7),
          y: sh * (0.42 + rng() * 0.18),
          r: sw * (0.05 + rng() * 0.07),
        })
      }

      // Flat bottom
      const bottomCount = isLong ? 7 : 4
      for (let i = 0; i < bottomCount; i++) {
        circles.push({
          x: sw * (0.15 + rng() * 0.7),
          y: sh * (0.6 + rng() * 0.06),
          r: sw * (0.06 + rng() * 0.05),
        })
      }
    }

    // Draw solid white mass
    c.fillStyle = '#fff'
    for (const ci of circles) {
      c.beginPath()
      c.arc(ci.x, ci.y, ci.r, 0, Math.PI * 2)
      c.fill()
    }

    // Shade with vertical gradient
    c.globalCompositeOperation = 'source-atop'
    const shade = c.createLinearGradient(0, 0, 0, sh)
    shade.addColorStop(0, '#ffffff')
    shade.addColorStop(0.25, '#f0f0f0')
    shade.addColorStop(0.5, '#d8d8d8')
    shade.addColorStop(0.75, '#b0b0b0')
    shade.addColorStop(1, '#888888')
    c.fillStyle = shade
    c.fillRect(0, 0, sw, sh)

    // Soft outer edge
    c.globalCompositeOperation = 'destination-out'
    const rx = isLong ? sw * 0.52 : sw * 0.5
    const ry = sh * 0.48
    const edgeFade = c.createRadialGradient(
      sw / 2, sh * 0.45, Math.min(rx, ry) * 0.65,
      sw / 2, sh * 0.45, Math.max(rx, ry) * 1.05,
    )
    edgeFade.addColorStop(0, 'rgba(0,0,0,0)')
    edgeFade.addColorStop(0.85, 'rgba(0,0,0,0)')
    edgeFade.addColorStop(1, 'rgba(0,0,0,0.35)')
    c.fillStyle = edgeFade
    c.fillRect(0, 0, sw, sh)

    stamps.push({ canvas: cvs, aspect: sw / sh, kind })
  }

  // Generate diverse set: 10 standard, 8 long, 6 tiny
  for (let i = 0; i < 10; i++) makeStamp('standard')
  for (let i = 0; i < 8; i++) makeStamp('long')
  for (let i = 0; i < 6; i++) makeStamp('tiny')

  return stamps
}

// ---------------------------------------------------------------------------
// Effect entry point
// ---------------------------------------------------------------------------

export function createSky(opts: SkyOptions): EffectInstance {
  const canvas = resolveCanvas(opts.canvas)
  const ctx = canvas.getContext('2d')!
  const screen = setupCanvas(canvas, opts.maxDpr ?? 1.5)

  let windSpeed = opts.windSpeed ?? 0.4
  let cloudCount = opts.clouds ?? 18
  let shipCount = opts.ships ?? 3
  let showZeppelins = opts.showZeppelins ?? true
  let showGalleons = opts.showGalleons ?? true
  let showCastle = opts.castle ?? true
  let timeMode: string = opts.timeOfDay ?? 'day'
  let timeOfDay: string = timeMode === 'auto' ? autoTimeOfDay() : timeMode
  let parallaxEnabled = opts.parallax ?? true
  let autoTimeInterval = 0

  let clouds: Cloud[] = []
  let floorPuffs: FloorPuff[] = []
  let ships: Ship[] = []
  let stars: Star[] = []
  let cloudStamps: CloudStamp[] = []

  let mouseX = 0.5, mouseY = 0.5
  let smoothMX = 0.5, smoothMY = 0.5
  let running = false
  let raf = 0
  let lastFrameTime = 0
  const FRAME_INTERVAL = 1000 / 30  // 30fps — slow-moving clouds don't need 60

  // Cached sky gradient (recreated only on timeOfDay or height change)
  let cachedSkyGrad: CanvasGradient | null = null
  let cachedSkyTime = ''
  let cachedSkyH = 0

  // Pre-rendered floor puff stamps (avoids per-frame radial gradient creation)
  interface PuffStamp { canvas: HTMLCanvasElement; isHighlight: boolean }
  let puffStamps: PuffStamp[] = []
  let puffStampTime = ''

  // Cached night cloud composites (avoids per-frame multi-pass compositing)
  let nightStampCache: Map<number, HTMLCanvasElement> = new Map()
  let nightStampTime = ''

  // Pre-sorted entity draw order (depth never changes, sort once)
  let sortedEntities: Entity[] = []

  // Offscreen canvas for castle (opacity + atmospheric perspective)
  const castleOff = document.createElement('canvas')
  const castleOffCtx = castleOff.getContext('2d')!
  const CW = 180, CH = 230

  // ------------------------------------------------------------------
  // Init helpers
  // ------------------------------------------------------------------

  // Time-based seed so each page load gets a unique arrangement
  const loadSeed = Date.now() % 100000

  function initClouds(): void {
    const W = screen.width, H = screen.height
    const rng = srand(loadSeed)
    clouds = []

    const standardIdx = cloudStamps.map((s, i) => s.kind === 'standard' ? i : -1).filter(i => i >= 0)
    const longIdx = cloudStamps.map((s, i) => s.kind === 'long' ? i : -1).filter(i => i >= 0)
    const tinyIdx = cloudStamps.map((s, i) => s.kind === 'tiny' ? i : -1).filter(i => i >= 0)

    function pick(arr: number[]): number { return arr[Math.floor(rng() * arr.length)]! }

    for (let i = 0; i < cloudCount; i++) {
      const depth = 0.05 + rng() * 0.9

      let stampIdx: number
      let kind: 'standard' | 'long' | 'tiny'
      if (depth < 0.25 && tinyIdx.length) {
        stampIdx = pick(tinyIdx)
        kind = 'tiny'
      } else if (rng() > 0.55 && longIdx.length) {
        stampIdx = pick(longIdx)
        kind = 'long'
      } else {
        stampIdx = pick(standardIdx.length ? standardIdx : [0])
        kind = 'standard'
      }

      const scale = kind === 'tiny'
        ? 0.2 + depth * 0.3 + rng() * 0.1
        : kind === 'long'
          ? 0.4 + depth * 0.7 + rng() * 0.2
          : 0.3 + depth * 0.65 + rng() * 0.2
      const w = (110 + rng() * 180) * scale

      clouds.push({
        x: -w * 0.3 + rng() * (W + w * 0.6),
        y: H * (0.02 + rng() * 0.52),
        w,
        depth,
        stamp: stampIdx,
        speed: (0.06 + depth * 0.12 + rng() * 0.05) * windSpeed,
        alpha: kind === 'tiny' ? 0.4 + rng() * 0.2 : 0.6 + depth * 0.25 + rng() * 0.1,
        flipX: rng() > 0.5,
      })
    }
  }

  function initCloudFloor(): void {
    const W = screen.width, H = screen.height
    const rng = srand(loadSeed + 271)
    floorPuffs = []
    const count = 60 + Math.floor(W / 20)
    for (let i = 0; i < count; i++) {
      const layer = rng() < 0.4 ? 0 : rng() < 0.7 ? 1 : 2
      floorPuffs.push({
        x: rng() * (W + 400) - 200,
        y: H * (0.72 + layer * 0.06 + rng() * 0.08),
        rx: 40 + rng() * 80 + layer * 20,
        ry: 18 + rng() * 20 + layer * 8,
        layer,
        speed: (0.03 + layer * 0.04 + rng() * 0.02) * windSpeed,
        alpha: 0.35 + layer * 0.2 + rng() * 0.1,
        isHighlight: rng() > 0.65,
      })
    }
    floorPuffs.sort((a, b) => a.layer - b.layer)
  }

  function initShips(): void {
    const W = screen.width, H = screen.height
    const rng = srand(loadSeed + 543)
    ships = []
    if (!showZeppelins && !showGalleons) return
    for (let i = 0; i < shipCount; i++) {
      const depth = 0.25 + rng() * 0.5
      let type: 'zeppelin' | 'galleon'
      if (showZeppelins && showGalleons) {
        type = rng() > 0.45 ? 'zeppelin' : 'galleon'
      } else {
        type = showZeppelins ? 'zeppelin' : 'galleon'
      }
      ships.push({
        x: W * 0.1 + rng() * W * 0.7,
        y: H * (0.08 + rng() * 0.45),
        scale: 0.4 + depth * 0.5 + rng() * 0.2,
        depth,
        speed: (0.04 + rng() * 0.08) * windSpeed,
        bob: rng() * Math.PI * 2,
        bobSpeed: 0.2 + rng() * 0.2,
        type,
      })
    }
  }

  function initStars(): void {
    const rng = srand(loadSeed + 817)
    stars = []
    for (let i = 0; i < 100; i++) {
      stars.push({
        x: rng(),
        y: rng() * 0.55,
        r: 0.4 + rng() * 1.4,
        tw: rng() * Math.PI * 2,
        spd: 0.5 + rng() * 1.5,
      })
    }
  }

  function initPuffStamps(): void {
    if (puffStampTime === timeOfDay) return
    const p = PALETTES[timeOfDay]!
    const [cr, cg, cb] = p.cloud
    const [sr, sg, sb] = p.shadow
    const isNight = timeOfDay === 'night'
    const dimFactor = isNight ? 0.35 : 1
    const hr = Math.min(cr + Math.round(40 * dimFactor), 255)
    const hg = Math.min(cg + Math.round(40 * dimFactor), 255)
    const hb = Math.min(cb + Math.round(40 * dimFactor), 255)

    puffStamps = []
    const size = 200  // stamp resolution

    for (const isHL of [true, false]) {
      const cvs = document.createElement('canvas')
      cvs.width = size; cvs.height = size
      const c = cvs.getContext('2d')!
      const cx = size / 2, cy = size / 2, r = size / 2

      let g: CanvasGradient
      if (isHL) {
        g = c.createRadialGradient(cx, cy - r * 0.3, r * 0.05, cx, cy, r)
        g.addColorStop(0, rgba(hr, hg, hb, 0.9))
        g.addColorStop(0.4, rgba(cr, cg, cb, 0.5))
        g.addColorStop(1, rgba(cr, cg, cb, 0))
      } else {
        g = c.createRadialGradient(cx, cy - r * 0.2, r * 0.05, cx, cy + r * 0.1, r)
        g.addColorStop(0, rgba(cr, cg, cb, 0.75))
        g.addColorStop(0.5, rgba(cr, cg, cb, 0.35))
        g.addColorStop(1, rgba(sr, sg, sb, 0))
      }
      c.fillStyle = g
      c.fillRect(0, 0, size, size)
      puffStamps.push({ canvas: cvs, isHighlight: isHL })
    }
    puffStampTime = timeOfDay
  }

  function rebuildEntityOrder(): void {
    sortedEntities = []
    for (const c of clouds) sortedEntities.push({ kind: 'cloud', d: c, depth: c.depth })
    for (const s of ships) sortedEntities.push({ kind: 'ship', d: s, depth: s.depth })
    if (showCastle) sortedEntities.push({ kind: 'castle', depth: 0.35 })
    sortedEntities.sort((a, b) => a.depth - b.depth)
  }

  function invalidateCaches(): void {
    cachedSkyGrad = null
    puffStampTime = ''
    nightStampTime = ''
    nightStampCache.clear()
  }

  function initAll(): void {
    if (cloudStamps.length === 0) cloudStamps = generateStamps()
    initClouds()
    initShips()
    initStars()
    initCloudFloor()
    initPuffStamps()
    rebuildEntityOrder()
  }

  // ------------------------------------------------------------------
  // Drawing
  // ------------------------------------------------------------------

  function drawSky(): void {
    const W = screen.width, H = screen.height
    if (!cachedSkyGrad || cachedSkyTime !== timeOfDay || cachedSkyH !== H) {
      const stops = PALETTES[timeOfDay]!.sky
      cachedSkyGrad = ctx.createLinearGradient(0, 0, 0, H)
      for (let i = 0; i < stops.length; i++) cachedSkyGrad.addColorStop(i / (stops.length - 1), stops[i]!)
      cachedSkyTime = timeOfDay
      cachedSkyH = H
    }
    ctx.fillStyle = cachedSkyGrad
    ctx.fillRect(0, 0, W, H)
  }

  function drawStars(t: number): void {
    if (timeOfDay !== 'night') return
    const W = screen.width, H = screen.height
    for (const s of stars) {
      const a = 0.3 + Math.sin(t * s.spd + s.tw) * 0.35
      ctx.fillStyle = rgba(255, 255, 255, a)
      ctx.beginPath()
      ctx.arc(s.x * W, s.y * H, s.r, 0, Math.PI * 2)
      ctx.fill()
    }
  }

  function drawCelestial(): void {
    const W = screen.width, H = screen.height
    const s = PALETTES[timeOfDay]!.sun
    const px = parallaxEnabled ? (smoothMX - 0.5) * -6 : 0
    const py = parallaxEnabled ? (smoothMY - 0.5) * -3 : 0
    const x = W * s.x + px
    const y = H * s.y + py

    const glow = ctx.createRadialGradient(x, y, s.r * 0.3, x, y, s.r * 5)
    glow.addColorStop(0, s.glow)
    glow.addColorStop(1, 'transparent')
    ctx.fillStyle = glow
    ctx.beginPath()
    ctx.arc(x, y, s.r * 5, 0, Math.PI * 2)
    ctx.fill()

    ctx.fillStyle = s.color
    ctx.beginPath()
    ctx.arc(x, y, s.r, 0, Math.PI * 2)
    ctx.fill()

    if (timeOfDay === 'night') {
      ctx.fillStyle = PALETTES.night!.sky[2]!
      ctx.beginPath()
      ctx.arc(x + s.r * 0.35, y - s.r * 0.1, s.r * 0.82, 0, Math.PI * 2)
      ctx.fill()
    }
  }

  function getNightStamp(stampIdx: number): HTMLCanvasElement {
    // Invalidate cache when timeOfDay changes
    if (nightStampTime !== timeOfDay) {
      nightStampCache.clear()
      nightStampTime = timeOfDay
    }
    const cached = nightStampCache.get(stampIdx)
    if (cached) return cached

    const stamp = cloudStamps[stampIdx]!
    const sw = stamp.canvas.width, sh = stamp.canvas.height
    const cvs = document.createElement('canvas')
    cvs.width = sw; cvs.height = sh
    const c = cvs.getContext('2d')!

    // Draw the original stamp (white body, gray bottom)
    c.drawImage(stamp.canvas, 0, 0)

    // Darken everything
    c.globalCompositeOperation = 'source-atop'
    c.fillStyle = 'rgba(15, 25, 50, 1)'
    c.fillRect(0, 0, sw, sh)

    // Silver edge glow — draw stamp slightly enlarged in multiple directions
    c.globalCompositeOperation = 'source-over'
    c.globalAlpha = 0.5
    const spread = 3
    for (let dx = -spread; dx <= spread; dx += spread) {
      for (let dy = -spread; dy <= spread; dy += spread) {
        if (dx === 0 && dy === 0) continue
        c.drawImage(stamp.canvas, dx, dy)
      }
    }
    c.globalAlpha = 1

    // Tint the glow silver
    c.globalCompositeOperation = 'source-atop'
    const silverGrad = c.createLinearGradient(0, 0, 0, sh)
    silverGrad.addColorStop(0, 'rgba(180, 200, 230, 1)')
    silverGrad.addColorStop(0.4, 'rgba(140, 165, 200, 1)')
    silverGrad.addColorStop(1, 'rgba(40, 60, 100, 1)')
    c.fillStyle = silverGrad
    c.fillRect(0, 0, sw, sh)

    nightStampCache.set(stampIdx, cvs)
    return cvs
  }

  function drawCloud(cloud: Cloud): void {
    const px = parallaxEnabled ? (smoothMX - 0.5) * (cloud.depth + 0.3) * -22 : 0
    const py = parallaxEnabled ? (smoothMY - 0.5) * (cloud.depth + 0.3) * -10 : 0
    const cx = cloud.x + px
    const cy = cloud.y + py

    const stamp = cloudStamps[cloud.stamp]
    if (!stamp) return
    const w = cloud.w
    const h = w / stamp.aspect

    const drawX = cx - w * 0.05
    const drawY = cy - h * 0.5
    const drawW = w * 1.1
    const drawH = h

    ctx.save()

    if (timeOfDay === 'night') {
      const nightCanvas = getNightStamp(cloud.stamp)
      ctx.globalAlpha = cloud.alpha * 0.8
      if (cloud.flipX) {
        ctx.scale(-1, 1)
        ctx.drawImage(nightCanvas, -(drawX + drawW), drawY, drawW, drawH)
      } else {
        ctx.drawImage(nightCanvas, drawX, drawY, drawW, drawH)
      }
    } else {
      // Day / sunset: draw stamp directly
      ctx.globalAlpha = cloud.alpha
      if (cloud.flipX) {
        ctx.scale(-1, 1)
        ctx.drawImage(stamp.canvas, -(drawX + drawW), drawY, drawW, drawH)
      } else {
        ctx.drawImage(stamp.canvas, drawX, drawY, drawW, drawH)
      }
    }

    ctx.restore()
  }

  function drawCloudFloor(): void {
    const W = screen.width, H = screen.height
    const p = PALETTES[timeOfDay]!
    const [cr, cg, cb] = p.cloud
    const isNight = timeOfDay === 'night'

    // Soft gradient fade from sky to cloud floor
    const fade = ctx.createLinearGradient(0, H * 0.65, 0, H * 0.78)
    fade.addColorStop(0, 'transparent')
    fade.addColorStop(1, rgba(cr, cg, cb, isNight ? 0.08 : 0.15))
    ctx.fillStyle = fade
    ctx.fillRect(0, H * 0.65, W, H * 0.15)

    // Dense cloud base at the very bottom
    const baseFade = ctx.createLinearGradient(0, H * 0.85, 0, H)
    baseFade.addColorStop(0, rgba(cr, cg, cb, isNight ? 0.15 : 0.3))
    baseFade.addColorStop(1, rgba(cr, cg, cb, isNight ? 0.35 : 0.7))
    ctx.fillStyle = baseFade
    ctx.fillRect(0, H * 0.85, W, H * 0.15)

    const px = parallaxEnabled ? (smoothMX - 0.5) * -8 : 0
    const alphaMult = isNight ? 0.4 : 1

    // Ensure stamps match current palette
    initPuffStamps()
    const hlStamp = puffStamps.find(s => s.isHighlight)!
    const shStamp = puffStamps.find(s => !s.isHighlight)!

    for (const puff of floorPuffs) {
      const x = puff.x + px * (puff.layer + 1) * 0.5
      const y = puff.y
      const a = puff.alpha * alphaMult
      const stamp = puff.isHighlight ? hlStamp : shStamp

      ctx.globalAlpha = a
      ctx.drawImage(stamp.canvas, x - puff.rx, y - puff.ry, puff.rx * 2, puff.ry * 2)
    }
    ctx.globalAlpha = 1
  }

  // ------------------------------------------------------------------
  // Ships
  // ------------------------------------------------------------------

  function drawZeppelin(x: number, y: number, s: number, t: number, ship: Ship): void {
    const [r, g, b] = PALETTES[timeOfDay]!.ship

    ctx.save()
    ctx.translate(x, y)
    ctx.scale(s, s)

    // Envelope
    ctx.fillStyle = rgba(r, g, b, 1)
    ctx.beginPath()
    ctx.moveTo(90, 0)
    ctx.bezierCurveTo(88, -22, 40, -30, 0, -30)
    ctx.bezierCurveTo(-40, -30, -80, -24, -92, -8)
    ctx.lineTo(-102, -5); ctx.lineTo(-102, 5); ctx.lineTo(-92, 8)
    ctx.bezierCurveTo(-80, 24, -40, 28, 0, 28)
    ctx.bezierCurveTo(40, 28, 88, 20, 90, 0)
    ctx.closePath()
    ctx.fill()

    // Highlight
    ctx.fillStyle = rgba(r + 30, g + 30, b + 30, 0.25)
    ctx.beginPath(); ctx.ellipse(10, -18, 55, 7, 0.02, 0, Math.PI * 2); ctx.fill()

    // Seams
    ctx.strokeStyle = rgba(r + 15, g + 15, b + 15, 0.3)
    ctx.lineWidth = 0.5
    for (let i = -60; i <= 60; i += 28) {
      ctx.beginPath(); ctx.moveTo(i, -28); ctx.lineTo(i, 26); ctx.stroke()
    }

    // Tail fins
    ctx.fillStyle = rgba(r, g, b, 0.9)
    ctx.beginPath(); ctx.moveTo(-82, -10); ctx.lineTo(-112, -28); ctx.lineTo(-108, -5); ctx.closePath(); ctx.fill()
    ctx.beginPath(); ctx.moveTo(-82, 10); ctx.lineTo(-112, 28); ctx.lineTo(-108, 5); ctx.closePath(); ctx.fill()
    ctx.beginPath(); ctx.moveTo(-88, 0); ctx.lineTo(-115, 0); ctx.lineTo(-108, -12); ctx.closePath(); ctx.fill()

    // Gondola
    ctx.fillStyle = rgba(r, g, b, 1)
    ctx.beginPath(); ctx.moveTo(15, 30); ctx.lineTo(-20, 30); ctx.lineTo(-18, 40); ctx.lineTo(13, 40); ctx.closePath(); ctx.fill()

    // Windows
    const wc = timeOfDay === 'night' ? 'rgba(255,200,100,1)' : timeOfDay === 'sunset' ? 'rgba(255,220,150,1)' : rgba(r + 40, g + 50, b + 60, 0.5)
    ctx.fillStyle = wc
    for (let i = -12; i <= 10; i += 8) ctx.fillRect(i - 2, 32, 4, 4)

    // Cables
    ctx.strokeStyle = rgba(r, g, b, 0.5); ctx.lineWidth = 0.8
    for (const cx of [-16, -4, 8]) {
      ctx.beginPath(); ctx.moveTo(cx, 26); ctx.lineTo(cx - 1, 30); ctx.stroke()
    }

    // Engine pod
    ctx.fillStyle = rgba(r, g, b, 0.8)
    ctx.beginPath(); ctx.ellipse(-22, 35, 6, 4, 0, 0, Math.PI * 2); ctx.fill()

    // Propeller
    const pa = t * 5 + ship.bob
    ctx.fillStyle = rgba(r, g, b, 0.6)
    ctx.save(); ctx.translate(-30, 35)
    for (let i = 0; i < 3; i++) {
      ctx.save()
      ctx.rotate(pa + i * Math.PI * 2 / 3)
      ctx.fillRect(-1, -10, 2, 20)
      ctx.restore()
    }
    ctx.beginPath(); ctx.arc(0, 0, 2, 0, Math.PI * 2); ctx.fill()
    ctx.restore()

    ctx.restore()
  }

  function drawGalleon(x: number, y: number, s: number, t: number, _ship: Ship): void {
    const [r, g, b] = PALETTES[timeOfDay]!.ship
    const wc = timeOfDay === 'night' ? 'rgba(255,200,100,1)' : timeOfDay === 'sunset' ? 'rgba(255,220,150,1)' : rgba(r + 35, g + 40, b + 50, 0.5)

    ctx.save()
    ctx.translate(x, y)
    ctx.scale(s, s)

    // Hull
    ctx.fillStyle = rgba(r, g, b, 1)
    ctx.beginPath()
    ctx.moveTo(65, -2); ctx.quadraticCurveTo(68, 6, 50, 14)
    ctx.lineTo(-35, 16); ctx.quadraticCurveTo(-55, 14, -58, 6)
    ctx.lineTo(-60, -4); ctx.lineTo(-58, -6); ctx.lineTo(60, -4)
    ctx.closePath(); ctx.fill()

    // Hull planking
    ctx.strokeStyle = rgba(r + 12, g + 12, b + 12, 0.3); ctx.lineWidth = 0.5
    ctx.beginPath()
    ctx.moveTo(-50, 4); ctx.quadraticCurveTo(0, 6, 55, 2)
    ctx.moveTo(-48, 10); ctx.quadraticCurveTo(0, 12, 50, 8)
    ctx.stroke()

    // Stern castle
    ctx.fillStyle = rgba(r, g, b, 1)
    ctx.fillRect(-58, -18, 26, 14)
    ctx.fillRect(-56, -29, 22, 12)
    ctx.fillRect(-58, -30, 26, 2)
    ctx.fillStyle = rgba(r - 5, g - 5, b - 5, 1)
    ctx.beginPath(); ctx.moveTo(-60, -4); ctx.lineTo(-62, -18); ctx.lineTo(-58, -18); ctx.lineTo(-58, -4); ctx.closePath(); ctx.fill()
    ctx.fillStyle = wc
    ctx.fillRect(-52, -24, 3, 4); ctx.fillRect(-46, -24, 3, 4); ctx.fillRect(-40, -24, 3, 4)
    ctx.fillRect(-52, -14, 3, 4); ctx.fillRect(-46, -14, 3, 4)

    // Forecastle
    ctx.fillStyle = rgba(r, g, b, 1)
    ctx.fillRect(38, -14, 22, 10); ctx.fillRect(36, -16, 26, 2)

    // Bowsprit
    ctx.fillStyle = rgba(r, g, b, 1)
    ctx.save(); ctx.translate(62, -5); ctx.rotate(-0.22)
    ctx.fillRect(-3, -1.5, 35, 3); ctx.restore()

    // Masts
    ctx.fillStyle = rgba(r, g, b, 1)
    ctx.fillRect(-30, -55, 3, 51)
    ctx.fillRect(5, -72, 3.5, 68)
    ctx.fillRect(35, -58, 3, 54)

    // Yards
    ctx.fillStyle = rgba(r, g, b, 0.8)
    ctx.fillRect(-12, -66, 32, 2); ctx.fillRect(-10, -48, 28, 2)
    ctx.fillRect(22, -52, 26, 2); ctx.fillRect(24, -38, 22, 2)
    ctx.fillRect(-42, -48, 22, 2)

    // Sails -- cloth wave
    function drawSail(sx: number, topY: number, botY: number, width: number, phase: number, alpha: number): void {
      const segCount = 6, segH = (botY - topY) / segCount
      ctx.fillStyle = rgba(r + 20, g + 20, b + 20, alpha)
      ctx.beginPath(); ctx.moveTo(sx, topY)
      for (let i = 0; i <= segCount; i++) {
        const sy = topY + i * segH
        ctx.lineTo(sx + Math.sin(Math.PI * i / segCount) * width + Math.sin(t * 1.8 - i * 0.5 + phase) * (2 + i * 0.5), sy)
      }
      ctx.lineTo(sx, botY); ctx.closePath(); ctx.fill()
      ctx.strokeStyle = rgba(r + 10, g + 10, b + 10, alpha * 0.5); ctx.lineWidth = 0.4; ctx.stroke()
    }
    drawSail(7, -64, -48, 22, 0, 0.55)
    drawSail(7, -46, -8, 20, 0.5, 0.5)
    drawSail(37, -50, -36, 16, 1.0, 0.5)
    drawSail(37, -34, -6, 14, 1.5, 0.45)
    drawSail(-29, -46, -8, 14, 2.0, 0.45)

    // Jib sails
    const jibWave = Math.sin(t * 1.5) * 3
    ctx.fillStyle = rgba(r + 15, g + 15, b + 15, 0.35)
    ctx.beginPath(); ctx.moveTo(31, -53); ctx.quadraticCurveTo(65 + jibWave, -32, 90, -12); ctx.lineTo(62, -4); ctx.closePath(); ctx.fill()
    ctx.fillStyle = rgba(r + 15, g + 15, b + 15, 0.25)
    ctx.beginPath(); ctx.moveTo(37, -46); ctx.quadraticCurveTo(60 + jibWave * 0.7, -26, 82, -7); ctx.lineTo(62, -4); ctx.closePath(); ctx.fill()

    // Crow's nests
    ctx.fillStyle = rgba(r, g, b, 1)
    ctx.fillRect(1, -70, 11, 3); ctx.fillRect(31, -56, 10, 2.5)

    // Flags -- wave RIGHT (cloth segments)
    ctx.strokeStyle = rgba(r, g, b, 1); ctx.lineWidth = 1
    ctx.beginPath(); ctx.moveTo(7, -72); ctx.lineTo(7, -82); ctx.stroke()
    ctx.fillStyle = rgba(r + 20, g + 12, b + 5, 0.9)
    ctx.beginPath(); ctx.moveTo(7, -81)
    for (let i = 1; i <= 6; i++) ctx.lineTo(7 + i * 3.5, -81 + Math.sin(t * 2.5 - i * 0.7) * (0.8 + i * 0.3))
    ctx.lineTo(7 + 24 + Math.sin(t * 2.2) * 2, -81 + 3.5)
    for (let i = 6; i >= 1; i--) ctx.lineTo(7 + i * 3.5, -81 + 7 + Math.sin(t * 2.5 - i * 0.7 + 0.3) * (0.8 + i * 0.25))
    ctx.lineTo(7, -81 + 7); ctx.closePath(); ctx.fill()

    ctx.beginPath(); ctx.moveTo(37, -58); ctx.lineTo(37, -66); ctx.stroke()
    ctx.fillStyle = rgba(r + 18, g + 10, b + 3, 0.85)
    ctx.beginPath(); ctx.moveTo(37, -65)
    for (let i = 1; i <= 4; i++) ctx.lineTo(37 + i * 3, -65 + Math.sin(t * 2.8 - i * 0.8 + 0.5) * (0.6 + i * 0.25))
    ctx.lineTo(37 + 15 + Math.sin(t * 2.5) * 1.5, -65 + 3)
    for (let i = 4; i >= 1; i--) ctx.lineTo(37 + i * 3, -65 + 5.5 + Math.sin(t * 2.8 - i * 0.8 + 0.8) * (0.6 + i * 0.2))
    ctx.lineTo(37, -65 + 5.5); ctx.closePath(); ctx.fill()

    // Rudder
    ctx.fillStyle = rgba(r, g, b, 0.9)
    ctx.save(); ctx.translate(-58, 12); ctx.rotate(0.02)
    ctx.fillRect(-2, -9, 5, 15); ctx.restore()

    ctx.restore()
  }

  function drawShip(ship: Ship, t: number): void {
    const W = screen.width
    const px = parallaxEnabled ? (smoothMX - 0.5) * (ship.depth + 0.3) * -25 : 0
    const py = parallaxEnabled ? (smoothMY - 0.5) * (ship.depth + 0.3) * -12 : 0
    const x = ship.x + px
    const bobY = Math.sin(t * ship.bobSpeed + ship.bob) * 5 * ship.scale
    const y = ship.y + py + bobY

    if (ship.type === 'zeppelin') {
      drawZeppelin(x, y, ship.scale, t, ship)
    } else {
      drawGalleon(x, y, ship.scale, t, ship)
    }

    // Wrap
    if (ship.x > W + 130 * ship.scale) ship.x = -130 * ship.scale
  }

  // ------------------------------------------------------------------
  // Castle
  // ------------------------------------------------------------------

  function drawCastle(t: number): void {
    if (!showCastle) return
    const W = screen.width, H = screen.height
    const p = PALETTES[timeOfDay]!
    const px = parallaxEnabled ? (smoothMX - 0.5) * -10 : 0
    const py = parallaxEnabled ? (smoothMY - 0.5) * -5 : 0
    const screenX = W * 0.82 + px
    const screenY = H * 0.28 + py + Math.sin(t * 0.15) * 3
    const [cr, cg, cb] = p.castle

    // Atmospheric perspective: blend castle color toward sky color
    const skyMid = PALETTES[timeOfDay]!.sky[Math.floor(PALETTES[timeOfDay]!.sky.length / 2)]!
    const sr = parseInt(skyMid.slice(1, 3), 16)
    const sg = parseInt(skyMid.slice(3, 5), 16)
    const sb = parseInt(skyMid.slice(5, 7), 16)
    const haze = 0.4
    const r = Math.round(cr + (sr - cr) * haze)
    const g = Math.round(cg + (sg - cg) * haze)
    const b = Math.round(cb + (sb - cb) * haze)
    const dr = Math.max(r - 12, 0), dg = Math.max(g - 12, 0), db = Math.max(b - 12, 0)
    const lit = timeOfDay === 'night' || timeOfDay === 'sunset'
    const wc = lit
      ? (timeOfDay === 'night' ? 'rgba(255,190,90,1)' : 'rgba(255,220,140,1)')
      : rgba(dr, dg, db, 1)

    // Render opaque on offscreen canvas
    castleOff.width = CW * 2
    castleOff.height = CH * 2
    castleOffCtx.setTransform(2, 0, 0, 2, 0, 0)
    castleOffCtx.clearRect(0, 0, CW, CH)
    castleOffCtx.save()
    castleOffCtx.translate(CW / 2, CH * 0.52)
    const cc = castleOffCtx

    // -- Floating island --
    cc.fillStyle = rgba(dr, dg, db, 1)
    cc.beginPath()
    cc.moveTo(-65, 36)
    cc.bezierCurveTo(-58, 55, -45, 80, -25, 68)
    cc.bezierCurveTo(-15, 88, -5, 78, 5, 70)
    cc.bezierCurveTo(15, 85, 30, 75, 40, 62)
    cc.bezierCurveTo(52, 72, 62, 60, 65, 36)
    cc.fill()
    cc.strokeStyle = rgba(dr + 8, dg + 8, db + 8, 1)
    cc.lineWidth = 0.7
    cc.beginPath()
    cc.moveTo(-35, 48); cc.quadraticCurveTo(-15, 56, 0, 50)
    cc.moveTo(5, 55); cc.quadraticCurveTo(20, 62, 35, 54)
    cc.moveTo(-20, 62); cc.quadraticCurveTo(0, 72, 18, 62)
    cc.stroke()

    cc.fillStyle = rgba(r, g, b, 1)
    cc.beginPath()
    cc.ellipse(0, 32, 78, 20, 0, 0, Math.PI * 2)
    cc.fill()
    cc.fillStyle = rgba(r + 6, g + 12, b - 2, 1)
    cc.beginPath()
    cc.ellipse(0, 28, 74, 9, 0, 0, Math.PI * 2)
    cc.fill()

    // Trees
    cc.fillStyle = rgba(r + 4, g + 10, b - 4, 1)
    cc.beginPath(); cc.arc(-56, 20, 8, 0, Math.PI * 2); cc.fill()
    cc.beginPath(); cc.arc(-48, 17, 6, 0, Math.PI * 2); cc.fill()
    cc.beginPath(); cc.arc(-62, 23, 5, 0, Math.PI * 2); cc.fill()
    cc.beginPath(); cc.arc(56, 20, 8, 0, Math.PI * 2); cc.fill()
    cc.beginPath(); cc.arc(48, 17, 6, 0, Math.PI * 2); cc.fill()
    cc.beginPath(); cc.arc(62, 23, 5, 0, Math.PI * 2); cc.fill()

    // -- Walls --
    cc.fillStyle = rgba(r, g, b, 1)
    cc.fillRect(-54, 0, 108, 24)
    for (let i = -52; i < 52; i += 8) cc.fillRect(i, -4, 5, 4)
    cc.fillStyle = rgba(r + 3, g + 3, b + 3, 1)
    cc.fillRect(-40, -14, 80, 18)
    for (let i = -38; i < 40; i += 7) cc.fillRect(i, -17, 4, 3)

    // -- Back turrets --
    cc.fillStyle = rgba(r - 3, g - 3, b - 3, 1)
    cc.fillRect(-20, -52, 10, 22)
    cc.beginPath(); cc.moveTo(-22, -52); cc.lineTo(-15, -60); cc.lineTo(-8, -52); cc.closePath(); cc.fill()
    cc.fillStyle = wc; cc.fillRect(-16.5, -44, 2.5, 5)
    cc.fillStyle = rgba(r - 3, g - 3, b - 3, 1)
    cc.fillRect(10, -52, 10, 22)
    cc.beginPath(); cc.moveTo(8, -52); cc.lineTo(15, -60); cc.lineTo(22, -52); cc.closePath(); cc.fill()
    cc.fillStyle = wc; cc.fillRect(14, -44, 2.5, 5)

    // -- Main keep --
    cc.fillStyle = rgba(r, g, b, 1)
    cc.fillRect(-15, -65, 30, 69)
    cc.beginPath(); cc.moveTo(-19, -65); cc.lineTo(0, -84); cc.lineTo(19, -65); cc.closePath(); cc.fill()
    for (let i = -15; i < 15; i += 7) cc.fillRect(i, -68, 5, 3)
    cc.fillStyle = wc
    cc.beginPath(); cc.arc(0, -51, 3.5, Math.PI, 0); cc.fillRect(-3.5, -51, 7, 5); cc.fill()
    cc.fillRect(-11, -48, 2.5, 6); cc.fillRect(8.5, -48, 2.5, 6)
    cc.beginPath(); cc.arc(0, -30, 3.5, Math.PI, 0); cc.fillRect(-3.5, -30, 7, 5); cc.fill()
    cc.fillRect(-11, -28, 2.5, 6); cc.fillRect(8.5, -28, 2.5, 6)

    // -- Left tower --
    cc.fillStyle = rgba(r, g, b, 1)
    cc.fillRect(-48, -42, 20, 46)
    cc.beginPath(); cc.moveTo(-51, -42); cc.lineTo(-38, -56); cc.lineTo(-25, -42); cc.closePath(); cc.fill()
    for (let i = -48; i < -28; i += 6) cc.fillRect(i, -45, 4, 3)
    cc.fillStyle = wc
    cc.beginPath(); cc.arc(-42, -33, 2.5, Math.PI, 0); cc.fillRect(-44.5, -33, 5, 4); cc.fill()
    cc.fillRect(-44.5, -22, 2.5, 5); cc.fillRect(-39.5, -22, 2.5, 5)

    // -- Right tower --
    cc.fillStyle = rgba(r, g, b, 1)
    cc.fillRect(28, -42, 20, 46)
    cc.beginPath(); cc.moveTo(25, -42); cc.lineTo(38, -56); cc.lineTo(51, -42); cc.closePath(); cc.fill()
    for (let i = 28; i < 48; i += 6) cc.fillRect(i, -45, 4, 3)
    cc.fillStyle = wc
    cc.beginPath(); cc.arc(42, -33, 2.5, Math.PI, 0); cc.fillRect(39.5, -33, 5, 4); cc.fill()
    cc.fillRect(39.5, -22, 2.5, 5); cc.fillRect(44.5, -22, 2.5, 5)

    // -- Connecting walls --
    cc.fillStyle = rgba(r, g, b, 1)
    cc.fillRect(-28, -8, 13, 12)
    cc.fillRect(15, -8, 13, 12)

    // -- Gate --
    cc.fillStyle = rgba(dr, dg, db, 1)
    cc.beginPath(); cc.arc(0, 14, 8, Math.PI, 0); cc.fillRect(-8, 14, 16, 10); cc.fill()
    cc.strokeStyle = rgba(r + 10, g + 10, b + 10, 1)
    cc.lineWidth = 0.6
    for (let i = -5; i <= 5; i += 2.5) { cc.beginPath(); cc.moveTo(i, 8); cc.lineTo(i, 24); cc.stroke() }
    for (let j = 10; j <= 22; j += 4) { cc.beginPath(); cc.moveTo(-7, j); cc.lineTo(7, j); cc.stroke() }

    // -- Main flag --
    cc.strokeStyle = rgba(r, g, b, 1); cc.lineWidth = 1.5
    cc.beginPath(); cc.moveTo(0, -84); cc.lineTo(0, -100); cc.stroke()
    cc.fillStyle = rgba(r + 20, g + 15, b + 10, 1)
    cc.beginPath(); cc.arc(0, -101, 2, 0, Math.PI * 2); cc.fill()

    const flagLen = 30, flagH = 11, seg = 8, segW = flagLen / seg
    cc.fillStyle = rgba(r + 25, g + 15, b + 5, 1)
    cc.beginPath(); cc.moveTo(0, -99)
    for (let i = 1; i <= seg; i++) { cc.lineTo(i * segW, -99 + Math.sin(t * 2.5 - i * 0.7) * (1.2 + i * 0.4)) }
    const tw = Math.sin(t * 2.5 - seg * 0.7) * (1.2 + seg * 0.4)
    cc.lineTo(flagLen + 5 + Math.sin(t * 2.2) * 2, -99 + flagH * 0.5 + tw * 0.5)
    for (let i = seg; i >= 1; i--) { cc.lineTo(i * segW, -99 + flagH + Math.sin(t * 2.5 - i * 0.7 + 0.3) * (1.2 + i * 0.35)) }
    cc.lineTo(0, -99 + flagH); cc.closePath(); cc.fill()
    cc.strokeStyle = rgba(r + 40, g + 25, b + 10, 1); cc.lineWidth = 0.5
    cc.beginPath(); cc.moveTo(0, -99 + flagH * 0.5)
    for (let i = 1; i <= seg; i++) { cc.lineTo(i * segW, -99 + flagH * 0.5 + Math.sin(t * 2.5 - i * 0.7 + 0.15) * (1.2 + i * 0.38)) }
    cc.stroke()

    // -- Left tower flag --
    cc.strokeStyle = rgba(r, g, b, 1); cc.lineWidth = 1
    cc.beginPath(); cc.moveTo(-38, -56); cc.lineTo(-38, -67); cc.stroke()
    cc.fillStyle = rgba(r + 18, g + 10, b + 3, 1)
    cc.beginPath(); cc.moveTo(-38, -66)
    for (let i = 1; i <= 5; i++) { cc.lineTo(-38 + i * 3, -66 + Math.sin(t * 2.8 - i * 0.8) * (0.8 + i * 0.25)) }
    cc.lineTo(-38 + 18 + Math.sin(t * 2.5) * 1.5, -66 + 3.5)
    for (let i = 5; i >= 1; i--) { cc.lineTo(-38 + i * 3, -66 + 6 + Math.sin(t * 2.8 - i * 0.8 + 0.3) * (0.8 + i * 0.2)) }
    cc.lineTo(-38, -66 + 6); cc.closePath(); cc.fill()

    // -- Right tower flag --
    cc.strokeStyle = rgba(r, g, b, 1); cc.lineWidth = 1
    cc.beginPath(); cc.moveTo(38, -56); cc.lineTo(38, -67); cc.stroke()
    cc.fillStyle = rgba(r + 18, g + 10, b + 3, 1)
    cc.beginPath(); cc.moveTo(38, -66)
    for (let i = 1; i <= 5; i++) { cc.lineTo(38 + i * 3, -66 + Math.sin(t * 2.8 - i * 0.8 + 0.5) * (0.8 + i * 0.25)) }
    cc.lineTo(38 + 18 + Math.sin(t * 2.5 + 0.5) * 1.5, -66 + 3.5)
    for (let i = 5; i >= 1; i--) { cc.lineTo(38 + i * 3, -66 + 6 + Math.sin(t * 2.8 - i * 0.8 + 0.8) * (0.6 + i * 0.2)) }
    cc.lineTo(38, -66 + 6); cc.closePath(); cc.fill()

    // -- Blit to main canvas --
    cc.restore()
    const dpr = Math.min(window.devicePixelRatio || 1, opts.maxDpr ?? 1.5)
    ctx.save()
    ctx.globalAlpha = 1.0
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0)
    ctx.drawImage(castleOff, screenX - CW / 2, screenY - CH * 0.52, CW, CH)
    ctx.restore()
  }

  // ------------------------------------------------------------------
  // Main loop
  // ------------------------------------------------------------------

  function draw(): void {
    if (!running) return
    raf = requestAnimationFrame(draw)

    const now = performance.now()
    if (now - lastFrameTime < FRAME_INTERVAL) return
    lastFrameTime = now

    const W = screen.width, H = screen.height
    const dpr = Math.min(window.devicePixelRatio || 1, opts.maxDpr ?? 1.5)
    const t = now / 1000
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0)

    smoothMX += (mouseX - smoothMX) * 0.03
    smoothMY += (mouseY - smoothMY) * 0.03

    drawSky()
    drawStars(t)
    drawCelestial()

    for (const e of sortedEntities) {
      if (e.kind === 'cloud') {
        const cloud = e.d as Cloud
        cloud.x += cloud.speed
        if (cloud.x > W + cloud.w * 0.3) cloud.x = -cloud.w * 1.2
        drawCloud(cloud)
      } else if (e.kind === 'ship') {
        const ship = e.d as Ship
        ship.x += ship.speed
        drawShip(ship, t)
      } else if (e.kind === 'castle') {
        drawCastle(t)
      }
    }

    // Cloud floor -- rendered in front of everything (nearest layer)
    for (const puff of floorPuffs) {
      puff.x += puff.speed
      if (puff.x - puff.rx > W + 100) puff.x = -puff.rx * 2
    }
    drawCloudFloor()
  }

  // ------------------------------------------------------------------
  // Mouse
  // ------------------------------------------------------------------

  function onMouseMove(e: MouseEvent): void {
    const W = screen.width, H = screen.height
    mouseX = e.clientX / W
    mouseY = e.clientY / H
  }

  // ------------------------------------------------------------------
  // Public API
  // ------------------------------------------------------------------

  return {
    start() {
      if (running) return
      running = true
      if (timeMode === 'auto') {
        timeOfDay = autoTimeOfDay()
        autoTimeInterval = window.setInterval(() => {
          const resolved = autoTimeOfDay()
          if (resolved !== timeOfDay) { timeOfDay = resolved; invalidateCaches(); initStars() }
        }, 60_000)
      }
      initAll()
      if (parallaxEnabled) document.addEventListener('mousemove', onMouseMove)
      draw()
    },

    destroy() {
      running = false
      cancelAnimationFrame(raf)
      if (autoTimeInterval) clearInterval(autoTimeInterval)
      document.removeEventListener('mousemove', onMouseMove)
      clouds = []
      floorPuffs = []
      ships = []
      stars = []
      cloudStamps = []
      sortedEntities = []
      puffStamps = []
      nightStampCache.clear()
      cachedSkyGrad = null
      screen.cleanup()
    },

    update(o) {
      let entityOrderDirty = false
      if (o.timeOfDay != null) {
        timeMode = o.timeOfDay as string
        if (timeMode === 'auto') {
          timeOfDay = autoTimeOfDay()
          if (!autoTimeInterval) {
            autoTimeInterval = window.setInterval(() => {
              const resolved = autoTimeOfDay()
              if (resolved !== timeOfDay) { timeOfDay = resolved; invalidateCaches(); initStars() }
            }, 60_000)
          }
        } else {
          if (autoTimeInterval) { clearInterval(autoTimeInterval); autoTimeInterval = 0 }
          timeOfDay = timeMode
        }
        invalidateCaches()
      }
      if (o.windSpeed != null) {
        windSpeed = o.windSpeed as number
        clouds.forEach(c => { c.speed = (0.08 + c.depth * 0.14) * windSpeed })
        ships.forEach(s => { s.speed = (0.04 + 0.04) * windSpeed })
        floorPuffs.forEach(p => { p.speed = (0.03 + p.layer * 0.04) * windSpeed })
      }
      if (o.clouds != null) { cloudCount = o.clouds as number; initClouds(); entityOrderDirty = true }
      if (o.ships != null) { shipCount = o.ships as number; initShips(); entityOrderDirty = true }
      if (o.showZeppelins != null || o.showGalleons != null) {
        if (o.showZeppelins != null) showZeppelins = o.showZeppelins as boolean
        if (o.showGalleons != null) showGalleons = o.showGalleons as boolean
        initShips()
        entityOrderDirty = true
      }
      if (o.castle != null) { showCastle = o.castle as boolean; entityOrderDirty = true }
      if (o.parallax != null) {
        parallaxEnabled = o.parallax as boolean
        if (parallaxEnabled) {
          document.addEventListener('mousemove', onMouseMove)
        } else {
          document.removeEventListener('mousemove', onMouseMove)
        }
      }
      if (entityOrderDirty) rebuildEntityOrder()
    },

    resize() {
      screen.resize()
      invalidateCaches()
      initAll()
    },
  }
}
