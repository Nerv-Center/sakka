import { srand } from '../core/canvas'
import type { PappiOptions, EffectInstance } from '../types'

const SVG_NS = 'http://www.w3.org/2000/svg'

interface PappiConfig {
  h: number
  w: number
  eyeR: number
  eyeGap: number
  eyeFromTop: number
  mx: number
  seed: number
  tilt: number
  depth: number
}

interface PappiInstance {
  el: SVGSVGElement
  bodyGroup: SVGGElement
  pupilL: SVGCircleElement
  pupilR: SVGCircleElement
  baseLX: number
  baseRX: number
  baseEyeY: number
  maxTravel: number
  svgW: number
  svgH: number
  lean: number
  restLean: number
  _centerX: number
}

const CONFIGS: PappiConfig[] = [
  // Group 1
  { h: 55,  w: 13, eyeR: 2.8, eyeGap: 6,  eyeFromTop: 0.26, mx: 5,   seed: 0,  tilt: -3,   depth: 0 },
  { h: 100, w: 18, eyeR: 3.5, eyeGap: 9,  eyeFromTop: 0.22, mx: -8,  seed: 1,  tilt: 4,    depth: 0 },
  { h: 75,  w: 14, eyeR: 3.0, eyeGap: 7,  eyeFromTop: 0.24, mx: -6,  seed: 2,  tilt: -2,   depth: 0 },
  { h: 125, w: 16, eyeR: 3.8, eyeGap: 8,  eyeFromTop: 0.20, mx: -7,  seed: 40, tilt: 1.5,  depth: 0 },
  // Group 2
  { h: 170, w: 22, eyeR: 4.5, eyeGap: 11, eyeFromTop: 0.17, mx: 18,  seed: 3,  tilt: -1.5, depth: 0 },
  { h: 50,  w: 12, eyeR: 2.5, eyeGap: 5,  eyeFromTop: 0.28, mx: -7,  seed: 41, tilt: 3,    depth: 0 },
  { h: 90,  w: 20, eyeR: 3.5, eyeGap: 9,  eyeFromTop: 0.23, mx: -6,  seed: 4,  tilt: -2.5, depth: 0 },
  // Group 3
  { h: 135, w: 30, eyeR: 4.5, eyeGap: 12, eyeFromTop: 0.18, mx: 15,  seed: 5,  tilt: 2,    depth: 0 },
  { h: 200, w: 24, eyeR: 5.0, eyeGap: 13, eyeFromTop: 0.14, mx: -9,  seed: 6,  tilt: -1,   depth: 0 },
  { h: 60,  w: 11, eyeR: 2.8, eyeGap: 6,  eyeFromTop: 0.26, mx: -6,  seed: 7,  tilt: -3,   depth: 0 },
  { h: 155, w: 19, eyeR: 4.5, eyeGap: 10, eyeFromTop: 0.16, mx: -8,  seed: 8,  tilt: 3,    depth: 0 },
  { h: 115, w: 34, eyeR: 4.2, eyeGap: 12, eyeFromTop: 0.20, mx: -7,  seed: 9,  tilt: -2.5, depth: 0 },
  { h: 180, w: 18, eyeR: 4.8, eyeGap: 10, eyeFromTop: 0.15, mx: -6,  seed: 10, tilt: 1,    depth: 0 },
  { h: 70,  w: 15, eyeR: 3.0, eyeGap: 7,  eyeFromTop: 0.25, mx: -7,  seed: 42, tilt: -3,   depth: 0 },
  // Group 4
  { h: 145, w: 28, eyeR: 4.2, eyeGap: 11, eyeFromTop: 0.19, mx: 16,  seed: 11, tilt: -3.5, depth: 0 },
  { h: 190, w: 21, eyeR: 5.0, eyeGap: 12, eyeFromTop: 0.15, mx: -8,  seed: 12, tilt: 0.5,  depth: 0 },
  { h: 45,  w: 10, eyeR: 2.5, eyeGap: 5,  eyeFromTop: 0.28, mx: -5,  seed: 43, tilt: 3.5,  depth: 0 },
  { h: 110, w: 25, eyeR: 3.8, eyeGap: 10, eyeFromTop: 0.21, mx: -7,  seed: 44, tilt: -2,   depth: 0 },
  { h: 165, w: 17, eyeR: 4.5, eyeGap: 9,  eyeFromTop: 0.16, mx: -8,  seed: 45, tilt: 2.5,  depth: 0 },
  { h: 80,  w: 22, eyeR: 3.2, eyeGap: 8,  eyeFromTop: 0.24, mx: -6,  seed: 13, tilt: 2.5,  depth: 0 },
  // Group 5
  { h: 150, w: 20, eyeR: 4.5, eyeGap: 10, eyeFromTop: 0.17, mx: 20,  seed: 14, tilt: -2,   depth: 0 },
  { h: 95,  w: 26, eyeR: 3.5, eyeGap: 10, eyeFromTop: 0.22, mx: -7,  seed: 15, tilt: 3,    depth: 0 },
  { h: 130, w: 15, eyeR: 4.0, eyeGap: 8,  eyeFromTop: 0.19, mx: -8,  seed: 46, tilt: -2.5, depth: 0 },
  // Group 6
  { h: 85,  w: 19, eyeR: 3.2, eyeGap: 8,  eyeFromTop: 0.23, mx: 18,  seed: 47, tilt: 3,    depth: 0 },
  { h: 65,  w: 13, eyeR: 2.8, eyeGap: 6,  eyeFromTop: 0.25, mx: -6,  seed: 48, tilt: -3.5, depth: 0 },
  // Lone stragglers
  { h: 105, w: 16, eyeR: 3.8, eyeGap: 8,  eyeFromTop: 0.21, mx: 14,  seed: 16, tilt: -3,   depth: 0 },
  { h: 140, w: 23, eyeR: 4.2, eyeGap: 11, eyeFromTop: 0.18, mx: 12,  seed: 49, tilt: 2,    depth: 0 },
  { h: 55,  w: 11, eyeR: 2.5, eyeGap: 5,  eyeFromTop: 0.27, mx: 16,  seed: 50, tilt: -2.5, depth: 0 },
]

/** Returns ground height (pixels from bottom) at a given screen X position */
function groundYAt(screenX: number): number {
  const W = window.innerWidth
  const t = screenX / W
  const edge = Math.sin(t * Math.PI)
  const damp = 0.3 + edge * 0.7
  return 80 + (
    Math.sin(t * 3.2 + 0.7) * 18 +
    Math.sin(t * 7.9 + 2.3) * 10 +
    Math.sin(t * 15.6 + 5.1) * 5 +
    Math.sin(t * 23.4 + 1.8) * 2
  ) * damp
}

function wavyBodyPath(cx: number, halfW: number, top: number, bottom: number, topR: number, rng: () => number): string {
  const bodyH = bottom - (top + topR)
  const segments = 4
  const segH = bodyH / segments

  const leftPts: { x: number; y: number }[] = []
  const rightPts: { x: number; y: number }[] = []
  for (let i = 0; i <= segments; i++) {
    const y = top + topR + i * segH
    const midFactor = Math.sin((i / segments) * Math.PI)
    const wobbleMax = halfW * 0.25
    const wobbleL = (rng() - 0.5) * 2 * wobbleMax * midFactor
    const wobbleR = (rng() - 0.5) * 2 * wobbleMax * midFactor
    leftPts.push({ x: cx - halfW + wobbleL, y })
    rightPts.push({ x: cx + halfW + wobbleR, y })
  }

  let d = `M ${leftPts[segments]!.x} ${bottom}`

  for (let i = segments - 1; i >= 0; i--) {
    const prev = leftPts[i + 1]!
    const cur = leftPts[i]!
    const cpY = (prev.y + cur.y) / 2
    d += ` C ${prev.x} ${cpY}, ${cur.x} ${cpY}, ${cur.x} ${cur.y}`
  }

  d += ` A ${topR} ${topR} 0 0 1 ${rightPts[0]!.x} ${rightPts[0]!.y}`

  for (let i = 1; i <= segments; i++) {
    const prev = rightPts[i - 1]!
    const cur = rightPts[i]!
    const cpY = (prev.y + cur.y) / 2
    d += ` C ${prev.x} ${cpY}, ${cur.x} ${cpY}, ${cur.x} ${cur.y}`
  }

  d += ` L ${rightPts[segments]!.x} ${bottom} Z`
  return d
}

function zigzagCollarPath(cx: number, halfW: number, collarY: number, rng: () => number): string {
  const teeth = 3 + Math.floor(rng() * 2)
  const toothH = 3 + rng() * 2
  const zigzagW = halfW * 0.9
  const toothW = (zigzagW * 2) / teeth

  let d = `M ${cx - zigzagW} ${collarY}`
  for (let i = 0; i < teeth; i++) {
    const x = cx - zigzagW + i * toothW
    const peakX = x + toothW / 2 + (rng() - 0.5) * 2
    const peakY = collarY + toothH + (rng() - 0.5) * 2
    const nextX = x + toothW + (rng() - 0.5) * 1.5
    const nextY = collarY + (rng() - 0.5) * 1.5
    d += ` L ${peakX} ${peakY}`
    d += ` L ${nextX} ${nextY}`
  }
  return d
}

function createPappusTuft(bodyGroup: SVGGElement, cx: number, topY: number, rng: () => number, outlineVar: string): void {
  const strands = 4 + Math.floor(rng() * 5)
  const length = 10 + rng() * 14
  const spread = 0.7 + rng() * 0.6
  const originY = topY + 1

  for (let i = 0; i < strands; i++) {
    const t = strands === 1 ? 0 : (i / (strands - 1)) - 0.5
    const angle = -Math.PI / 2 + t * spread * 2 + (rng() - 0.5) * 0.4
    const len = length * (0.5 + rng() * 0.8)

    const midLen = len * (0.3 + rng() * 0.3)
    const kink = (rng() - 0.5) * 0.5
    const midX = cx + Math.cos(angle) * midLen
    const midY = originY + Math.sin(angle) * midLen
    const tipX = cx + Math.cos(angle + kink) * len
    const tipY = originY + Math.sin(angle + kink) * len

    const strand = document.createElementNS(SVG_NS, 'path')
    strand.setAttribute('d', `M ${cx} ${originY} L ${midX} ${midY} L ${tipX} ${tipY}`)
    strand.setAttribute('fill', 'none')
    strand.setAttribute('stroke', outlineVar)
    strand.setAttribute('stroke-width', '1.2')
    strand.setAttribute('stroke-linecap', 'round')
    strand.setAttribute('stroke-linejoin', 'round')
    bodyGroup.appendChild(strand)
  }
}

function createSinglePappi(cfg: PappiConfig, outlineVar: string, scleraVar: string, pupilVar: string, bodyFillVar: string, outlineW: string): PappiInstance {
  const { h, w, eyeR, eyeGap, eyeFromTop, seed, tilt } = cfg
  const rng = srand(seed)
  const halfW = w / 2
  const topR = halfW
  const padSide = 20
  const padTop = 25
  const svgW = w + padSide * 2
  const svgH = h + padTop + 5
  const cx = svgW / 2
  const bottom = svgH - 2
  const top = bottom - h
  const eyeCY = top + topR + (h - topR) * eyeFromTop
  const pupilR = eyeR * 0.5
  const collarY = top + topR * 4.8

  const svg = document.createElementNS(SVG_NS, 'svg')
  svg.setAttribute('width', String(svgW))
  svg.setAttribute('height', String(svgH))
  svg.setAttribute('viewBox', `0 0 ${svgW} ${svgH}`)
  svg.style.position = 'absolute'
  svg.style.transformOrigin = 'bottom center'

  const bodyGroup = document.createElementNS(SVG_NS, 'g') as SVGGElement

  // Body
  const bodyEl = document.createElementNS(SVG_NS, 'path')
  bodyEl.setAttribute('d', wavyBodyPath(cx, halfW, top, bottom, topR, rng))
  bodyEl.setAttribute('fill', bodyFillVar)
  bodyEl.setAttribute('stroke', outlineVar)
  bodyEl.setAttribute('stroke-width', outlineW)
  bodyEl.setAttribute('stroke-linejoin', 'round')
  bodyGroup.appendChild(bodyEl)

  // Collar
  const collar = document.createElementNS(SVG_NS, 'path')
  collar.setAttribute('d', zigzagCollarPath(cx, halfW, collarY, rng))
  collar.setAttribute('fill', 'none')
  collar.setAttribute('stroke', outlineVar)
  collar.style.strokeWidth = outlineW
  collar.setAttribute('stroke-linejoin', 'round')
  collar.setAttribute('stroke-linecap', 'round')
  bodyGroup.appendChild(collar)

  // Pappus tuft
  createPappusTuft(bodyGroup, cx, top, rng, outlineVar)

  // Eyes
  const eyeLX = cx - eyeGap / 2
  const eyeRX = cx + eyeGap / 2

  for (const ex of [eyeLX, eyeRX]) {
    const sclera = document.createElementNS(SVG_NS, 'circle')
    sclera.setAttribute('cx', String(ex))
    sclera.setAttribute('cy', String(eyeCY))
    sclera.setAttribute('r', String(eyeR))
    sclera.setAttribute('fill', scleraVar)
    sclera.setAttribute('stroke', outlineVar)
    sclera.setAttribute('stroke-width', '1.2')
    bodyGroup.appendChild(sclera)
  }

  const pupilLEl = document.createElementNS(SVG_NS, 'circle')
  pupilLEl.setAttribute('cx', String(eyeLX))
  pupilLEl.setAttribute('cy', String(eyeCY))
  pupilLEl.setAttribute('r', String(pupilR))
  pupilLEl.setAttribute('fill', pupilVar)
  bodyGroup.appendChild(pupilLEl)

  const pupilREl = document.createElementNS(SVG_NS, 'circle')
  pupilREl.setAttribute('cx', String(eyeRX))
  pupilREl.setAttribute('cy', String(eyeCY))
  pupilREl.setAttribute('r', String(pupilR))
  pupilREl.setAttribute('fill', pupilVar)
  bodyGroup.appendChild(pupilREl)

  svg.appendChild(bodyGroup)

  return {
    el: svg,
    bodyGroup,
    pupilL: pupilLEl,
    pupilR: pupilREl,
    baseLX: eyeLX,
    baseRX: eyeRX,
    baseEyeY: eyeCY,
    maxTravel: eyeR - pupilR - 0.3,
    svgW,
    svgH,
    lean: tilt,
    restLean: tilt,
    _centerX: 0,
  }
}

export function createPappi(opts: PappiOptions): EffectInstance {
  // Resolve the canvas parameter as the container element (pappi is DOM-based, not canvas-based)
  let container: HTMLElement
  if (typeof opts.canvas === 'string') {
    const el = document.querySelector(opts.canvas)
    if (!el) throw new Error(`sakka-effects pappi: container not found: ${opts.canvas}`)
    container = el as HTMLElement
  } else {
    // If given a canvas element, use its parent as the container
    container = opts.canvas.parentElement ?? document.body
  }

  let currentMode: 'dark' | 'light' = opts.mode ?? 'dark'
  let animId = 0

  // Color variables based on mode
  function getColors() {
    if (currentMode === 'light') {
      return {
        bg: '#f5f3f0',
        outline: 'rgba(0,0,0,0.65)',
        outlineW: '1.8',
        bodyFill: 'none',
        eyeSclera: '#fff',
        eyePupil: '#1a1a1a',
        groundStroke: 'rgba(0,0,0,0.65)',
      }
    }
    return {
      bg: '#000',
      outline: 'rgba(255,255,255,0.7)',
      outlineW: '1.8',
      bodyFill: 'none',
      eyeSclera: '#fff',
      eyePupil: '#000',
      groundStroke: 'rgba(255,255,255,0.7)',
    }
  }

  // Create wrapper elements
  const wrapper = document.createElement('div')
  wrapper.style.cssText = 'position:fixed;inset:0;overflow:hidden;pointer-events:none;z-index:0;'
  container.appendChild(wrapper)

  // Background
  const bgDiv = document.createElement('div')
  bgDiv.style.cssText = 'position:fixed;inset:0;z-index:0;transition:background 0.6s ease;'
  wrapper.appendChild(bgDiv)

  // Ground SVG
  const groundSvg = document.createElementNS(SVG_NS, 'svg')
  groundSvg.style.cssText = 'position:fixed;bottom:0;left:0;width:100%;height:14vh;pointer-events:none;z-index:0;'
  groundSvg.setAttribute('preserveAspectRatio', 'none')
  wrapper.appendChild(groundSvg)

  // Pappi row
  const pappiRow = document.createElement('div')
  pappiRow.style.cssText = 'position:fixed;bottom:0;left:0;right:0;height:0;pointer-events:none;'
  wrapper.appendChild(pappiRow)

  // Create all pappis
  const colors = getColors()
  const hattis: PappiInstance[] = []
  for (const cfg of CONFIGS) {
    const h = createSinglePappi(cfg, colors.outline, colors.eyeSclera, colors.eyePupil, colors.bodyFill, colors.outlineW)
    pappiRow.appendChild(h.el)
    hattis.push(h)
  }

  // Build ground
  function buildGround() {
    const W = window.innerWidth
    const rect = groundSvg.getBoundingClientRect()
    const svgH = rect.height || window.innerHeight * 0.14
    groundSvg.setAttribute('viewBox', `0 0 ${W} ${svgH}`)

    const steps = 80
    let d = `M 0 ${svgH}`
    for (let i = 0; i <= steps; i++) {
      const x = (i / steps) * W
      const y = svgH - groundYAt(x)
      d += ` L ${x} ${y}`
    }
    d += ` L ${W} ${svgH} Z`

    groundSvg.innerHTML = ''
    const path = document.createElementNS(SVG_NS, 'path')
    path.setAttribute('d', d)
    path.setAttribute('fill', 'none')
    path.setAttribute('stroke', colors.groundStroke)
    path.setAttribute('stroke-width', colors.outlineW)
    groundSvg.appendChild(path)
  }

  // Layout pappis
  function layoutPappis() {
    const viewW = window.innerWidth
    const count = CONFIGS.length
    const edgeMargin = 25
    const availW = viewW - edgeMargin * 2
    const clusterGap = 8
    const groupGap = 35

    let naturalW = 0
    for (let j = 0; j < count; j++) {
      naturalW += CONFIGS[j]!.w
      if (j > 0) naturalW += (CONFIGS[j]!.mx > 0 ? groupGap : clusterGap)
    }
    const gScale = Math.min(1, availW / naturalW)

    let curX = edgeMargin
    for (let j = 0; j < count; j++) {
      const h = hattis[j]!
      const cfg = CONFIGS[j]!
      const bodyW = cfg.w * gScale
      const padSide = 20

      if (j > 0) {
        const gap = cfg.mx > 0 ? groupGap * gScale : clusterGap * gScale
        curX += gap
      }

      const svgLeft = curX - padSide * gScale
      h.el.style.left = svgLeft + 'px'
      h.el.style.width = (h.svgW * gScale) + 'px'
      h.el.style.height = (h.svgH * gScale) + 'px'
      h.el.style.zIndex = '1'
      h.el.style.opacity = '1'

      h._centerX = curX + bodyW / 2
      curX += bodyW
    }

    const totalUsed = curX - edgeMargin
    const gOffset = (availW - totalUsed) / 2
    for (let j = 0; j < count; j++) {
      hattis[j]!.el.style.left = (parseFloat(hattis[j]!.el.style.left) + gOffset) + 'px'
      hattis[j]!._centerX += gOffset
      const groundOffset = groundYAt(hattis[j]!._centerX)
      hattis[j]!.el.style.bottom = (groundOffset - 2) + 'px'
    }
  }

  function applyMode() {
    const c = getColors()
    bgDiv.style.background = c.bg
    // Rebuild ground with new colors
    buildGround()
    // Update all pappis stroke/fill colors
    for (const h of hattis) {
      const paths = h.bodyGroup.querySelectorAll('path')
      paths.forEach(p => {
        if (p.getAttribute('stroke')) p.setAttribute('stroke', c.outline)
        if (p.style.strokeWidth) p.style.strokeWidth = c.outlineW
        const fill = p.getAttribute('fill')
        if (fill && fill !== 'none') p.setAttribute('fill', c.bodyFill)
      })
      const circles = h.bodyGroup.querySelectorAll('circle')
      circles.forEach(circ => {
        if (circ.getAttribute('stroke')) circ.setAttribute('stroke', c.outline)
        const fill = circ.getAttribute('fill')
        if (fill === '#fff' || fill === c.eyeSclera) circ.setAttribute('fill', c.eyeSclera)
        else circ.setAttribute('fill', c.eyePupil)
      })
    }
  }

  function resize() {
    buildGround()
    layoutPappis()
  }

  // Eye tracking
  let mouseX = window.innerWidth / 2
  let mouseY = window.innerHeight / 2
  const onMouseMove = (e: MouseEvent) => { mouseX = e.clientX; mouseY = e.clientY }
  document.addEventListener('mousemove', onMouseMove)

  const pupilState = hattis.map(() => ({ x: 0, y: 0 }))

  function updateEyes() {
    for (let i = 0; i < hattis.length; i++) {
      const h = hattis[i]!
      const rect = h.el.getBoundingClientRect()
      if (rect.width === 0) continue

      const svgCX = rect.left + rect.width / 2
      const scaleY = rect.height / h.svgH
      const eyeScreenY = rect.top + h.baseEyeY * scaleY

      const dx = mouseX - svgCX
      const dy = mouseY - eyeScreenY
      const angle = Math.atan2(dy, dx)
      const dist = Math.sqrt(dx * dx + dy * dy)
      const factor = Math.min(dist / 400, 1)

      const targetX = Math.cos(angle) * h.maxTravel * factor
      const targetY = Math.sin(angle) * h.maxTravel * factor

      const st = pupilState[i]!
      st.x += (targetX - st.x) * 0.12
      st.y += (targetY - st.y) * 0.12

      h.pupilL.setAttribute('cx', String(h.baseLX + st.x))
      h.pupilL.setAttribute('cy', String(h.baseEyeY + st.y))
      h.pupilR.setAttribute('cx', String(h.baseRX + st.x))
      h.pupilR.setAttribute('cy', String(h.baseEyeY + st.y))

      const cursorLean = Math.max(-2.5, Math.min(2.5, (dx / 400) * 2.5))
      const targetLean = h.restLean + cursorLean
      h.lean += (targetLean - h.lean) * 0.04
      h.bodyGroup.setAttribute('transform', `rotate(${h.lean}, ${h.svgW / 2}, ${h.svgH - 2})`)
    }

    animId = requestAnimationFrame(updateEyes)
  }

  applyMode()
  resize()
  window.addEventListener('resize', resize)

  return {
    start() { updateEyes() },
    destroy() {
      cancelAnimationFrame(animId)
      window.removeEventListener('resize', resize)
      document.removeEventListener('mousemove', onMouseMove)
      wrapper.remove()
    },
    update(newOpts) {
      if ('mode' in newOpts) {
        const m = newOpts.mode as 'dark' | 'light'
        if (m !== currentMode) {
          currentMode = m
          applyMode()
        }
      }
    },
    resize,
  }
}
