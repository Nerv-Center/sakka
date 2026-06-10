import { resolveCanvas } from '../core/canvas'
import { drawVignette } from '../core/vignette'
import type { PrismOptions, EffectInstance } from '../types'

interface Point { x: number; y: number }

interface Face {
  p0: Point
  p1: Point
  dx: number
  dy: number
  len: number
  nx: number
  ny: number
  normalAngle: number
}

interface Beam {
  faceIdx: number
  entryT: number
  beamAngle: number
  startTime: number
}

const RAINBOW_COLORS = [
  '#ff0000', '#ff4400', '#ff8800', '#ffcc00',
  '#88ff00', '#00cc44', '#0088ff', '#4400ff', '#8800cc',
]

const RAINBOW_IOR = [1.330, 1.333, 1.336, 1.339, 1.342, 1.345, 1.350, 1.355, 1.360]
const N_AVG = 1.345
const BEAM_SPEED = 1200
const FADE_DURATION = 2

function snellRefract(angle: number, n1: number, n2: number): number | null {
  const s = Math.sin(angle) * n1 / n2
  if (Math.abs(s) > 1) return null
  return Math.asin(s)
}

/** Build a triangle centered at (cx, cy) with the given width, returning 3 vertices */
function buildTriangle(cx: number, cy: number, triW: number): Point[] {
  const triH = triW * Math.sqrt(3) / 2
  return [
    { x: cx, y: cy - triH * 0.45 },        // apex
    { x: cx + triW / 2, y: cy + triH * 0.55 }, // bottom-right
    { x: cx - triW / 2, y: cy + triH * 0.55 }, // bottom-left
  ]
}

function buildFaces(verts: Point[]): Face[] {
  const faces: Face[] = []
  for (let f = 0; f < 3; f++) {
    const p0 = verts[f]!
    const p1 = verts[(f + 1) % 3]!
    const opp = verts[(f + 2) % 3]!
    const dx = p1.x - p0.x
    const dy = p1.y - p0.y
    const len = Math.sqrt(dx * dx + dy * dy)
    let nx = -dy / len
    let ny = dx / len
    const midX = (p0.x + p1.x) / 2
    const midY = (p0.y + p1.y) / 2
    if (nx * (opp.x - midX) + ny * (opp.y - midY) > 0) { nx = -nx; ny = -ny }
    faces.push({ p0, p1, dx, dy, len, nx, ny, normalAngle: Math.atan2(ny, nx) })
  }
  return faces
}

export function createPrism(opts: PrismOptions): EffectInstance {
  const canvas = resolveCanvas(opts.canvas)
  const ctx = canvas.getContext('2d')!

  let W = 0, H = 0
  let animId = 0
  let glow = opts.glow ?? 10
  let beamInterval = opts.beamInterval ?? 4
  let strictValidation = opts.strictValidation ?? false
  let dispersionScale = opts.dispersionScale ?? 12

  const beams: Beam[] = []
  let lastBeamTime = 0

  // Default triangle: centered in screen, 200px wide
  let triW = 200
  let cx = 0, cy = 0

  function resize() {
    W = window.innerWidth
    H = window.innerHeight
    canvas.width = W
    canvas.height = H
    cx = W / 2
    cy = H / 2
    triW = Math.min(W, H) * 0.3
  }

  function spawnBeam(now: number, faces: Face[]) {
    for (let attempt = 0; attempt < 30; attempt++) {
      const faceIdx = Math.floor(Math.random() * 3)
      const face = faces[faceIdx]!
      const entryT = 0.2 + Math.random() * 0.6
      const towardFace = face.normalAngle + Math.PI
      const beamAngle = towardFace + (Math.random() - 0.5) * 0.8

      // Validate: does the internal ray hit another face?
      const ep = { x: face.p0.x + face.dx * entryT, y: face.p0.y + face.dy * entryT }
      const inward = face.normalAngle + Math.PI
      let inc = beamAngle - inward
      while (inc > Math.PI) inc -= 2 * Math.PI
      while (inc < -Math.PI) inc += 2 * Math.PI
      const ref = snellRefract(inc, 1.0, N_AVG)
      if (ref === null) continue

      const intA = inward + ref
      const intDx2 = Math.cos(intA)
      const intDy2 = Math.sin(intA)

      let valid = false
      for (let f2 = 0; f2 < 3; f2++) {
        if (f2 === faceIdx) continue
        const ef = faces[f2]!
        const den = intDx2 * ef.dy - intDy2 * ef.dx
        if (Math.abs(den) < 0.001) continue
        const tH = ((ef.p0.x - ep.x) * ef.dy - (ef.p0.y - ep.y) * ef.dx) / den
        const sH = ((ef.p0.x - ep.x) * intDy2 - (ef.p0.y - ep.y) * intDx2) / den
        if (tH < 0.01 || sH < 0.05 || sH > 0.95) continue

        valid = true

        if (strictValidation) {
          const dotEx = Math.abs(intDx2 * (-ef.nx) + intDy2 * (-ef.ny))
          const incEx = Math.acos(Math.max(0, Math.min(1, dotEx)))
          const criticalAngle = Math.asin(1.0 / N_AVG)
          if (incEx > criticalAngle * 0.95) { valid = false; continue }
        }
        break
      }
      if (valid) {
        beams.push({ faceIdx, entryT, beamAngle, startTime: now })
        break
      }
    }
    while (beams.length > 4) beams.shift()
    lastBeamTime = now
  }

  function render() {
    const now = performance.now() / 1000
    const verts = buildTriangle(cx, cy, triW)
    const faces = buildFaces(verts)

    if (now - lastBeamTime > beamInterval || beams.length === 0) {
      spawnBeam(now, faces)
    }

    ctx.fillStyle = '#000'
    ctx.fillRect(0, 0, W, H)

    // Draw triangle outline
    ctx.strokeStyle = 'rgba(255, 255, 255, 0.15)'
    ctx.lineWidth = 1.5
    ctx.beginPath()
    ctx.moveTo(verts[0]!.x, verts[0]!.y)
    ctx.lineTo(verts[1]!.x, verts[1]!.y)
    ctx.lineTo(verts[2]!.x, verts[2]!.y)
    ctx.closePath()
    ctx.stroke()
    ctx.fillStyle = 'rgba(255, 255, 255, 0.02)'
    ctx.fill()

    // Draw each beam
    const beamLength = Math.max(W, H) * 1.5

    for (const beam of beams) {
      const elapsed = now - beam.startTime
      const entryFace = faces[beam.faceIdx]!

      const entryPoint = {
        x: entryFace.p0.x + entryFace.dx * beam.entryT,
        y: entryFace.p0.y + entryFace.dy * beam.entryT,
      }

      // Beam source
      const beamDirX = Math.cos(beam.beamAngle)
      const beamDirY = Math.sin(beam.beamAngle)
      let bestBackT = Infinity
      if (Math.abs(beamDirX) > 0.001) {
        const tLeft = -entryPoint.x / beamDirX
        const tRight = (W - entryPoint.x) / beamDirX
        if (tLeft < 0) bestBackT = Math.min(bestBackT, Math.abs(tLeft))
        if (tRight < 0) bestBackT = Math.min(bestBackT, Math.abs(tRight))
      }
      if (Math.abs(beamDirY) > 0.001) {
        const tTop = -entryPoint.y / beamDirY
        const tBot = (H - entryPoint.y) / beamDirY
        if (tTop < 0) bestBackT = Math.min(bestBackT, Math.abs(tTop))
        if (tBot < 0) bestBackT = Math.min(bestBackT, Math.abs(tBot))
      }
      if (bestBackT === Infinity) bestBackT = 1000
      const beamStartX = entryPoint.x - beamDirX * bestBackT
      const beamStartY = entryPoint.y - beamDirY * bestBackT

      // Animation phases
      const incomingDist = Math.sqrt((entryPoint.x - beamStartX) ** 2 + (entryPoint.y - beamStartY) ** 2)
      const incomingTime = incomingDist / BEAM_SPEED
      const incomingProgress = Math.min(1, elapsed / incomingTime)
      const rainbowElapsed = Math.max(0, elapsed - incomingTime - 0.1)
      const rainbowProgress = rainbowElapsed * BEAM_SPEED
      const totalTime = incomingTime + 0.1 + beamLength / BEAM_SPEED
      const fadeStart = totalTime
      const opacity = elapsed > fadeStart ? Math.max(0, 1 - (elapsed - fadeStart) / FADE_DURATION) : 1
      if (opacity <= 0) continue

      // Draw incoming white beam
      const beamEndX = beamStartX + (entryPoint.x - beamStartX) * incomingProgress
      const beamEndY = beamStartY + (entryPoint.y - beamStartY) * incomingProgress
      for (let g = 3; g >= 0; g--) {
        const alpha = (g === 0 ? 0.9 : 0.1 * (4 - g) * (glow / 10)) * opacity
        const width = 6 + g * 8 * (glow / 10)
        ctx.strokeStyle = `rgba(255, 255, 255, ${alpha})`
        ctx.lineWidth = width
        ctx.beginPath()
        ctx.moveTo(beamStartX, beamStartY)
        ctx.lineTo(beamEndX, beamEndY)
        ctx.stroke()
      }

      // Refraction
      const inwardAngle = entryFace.normalAngle + Math.PI
      let incidentAngle = beam.beamAngle - inwardAngle
      while (incidentAngle > Math.PI) incidentAngle -= 2 * Math.PI
      while (incidentAngle < -Math.PI) incidentAngle += 2 * Math.PI

      for (let i = 0; i < RAINBOW_COLORS.length; i++) {
        const n_glass = RAINBOW_IOR[i]!
        const refEntry = snellRefract(incidentAngle, 1.0, n_glass)
        if (refEntry === null) continue

        const internalAngle = inwardAngle + refEntry
        const intDxR = Math.cos(internalAngle)
        const intDyR = Math.sin(internalAngle)

        // Find exit face
        let bestT = Infinity
        let exitFace: Face | null = null

        for (let f = 0; f < 3; f++) {
          if (f === beam.faceIdx) continue
          const face = faces[f]!
          const denom = intDxR * face.dy - intDyR * face.dx
          if (Math.abs(denom) < 0.001) continue
          const tHit = ((face.p0.x - entryPoint.x) * face.dy - (face.p0.y - entryPoint.y) * face.dx) / denom
          const sHit = ((face.p0.x - entryPoint.x) * intDyR - (face.p0.y - entryPoint.y) * intDxR) / denom
          if (tHit > 0.01 && sHit > 0 && sHit < 1 && tHit < bestT) {
            bestT = tHit
            exitFace = face
          }
        }

        if (!exitFace) continue

        const exitPoint = {
          x: entryPoint.x + intDxR * bestT,
          y: entryPoint.y + intDyR * bestT,
        }

        // Exit refraction
        const inwardExitNx = -exitFace.nx
        const inwardExitNy = -exitFace.ny
        const dotIn = intDxR * inwardExitNx + intDyR * inwardExitNy
        const crossIn = intDxR * inwardExitNy - intDyR * inwardExitNx
        let incidentOnExit = Math.acos(Math.max(-1, Math.min(1, dotIn)))
        if (incidentOnExit > Math.PI / 2) incidentOnExit = Math.PI - incidentOnExit
        const signedIncidentOnExit = crossIn >= 0 ? incidentOnExit : -incidentOnExit

        const refExit = snellRefract(signedIncidentOnExit, n_glass, 1.0)
        if (refExit === null) continue // TIR

        const refExitAvg = snellRefract(signedIncidentOnExit, N_AVG, 1.0)
        const dispOffset = refExit - (refExitAvg || 0)
        const exitAngle = exitFace.normalAngle + (refExitAvg || 0) + dispOffset * dispersionScale

        const rayLen = Math.min(beamLength, rainbowProgress)
        if (rayLen <= 0 || incomingProgress < 1) continue

        const endX = exitPoint.x + Math.cos(exitAngle) * rayLen
        const endY = exitPoint.y + Math.sin(exitAngle) * rayLen

        for (let g = 3; g >= 0; g--) {
          const alpha = (g === 0 ? 0.8 : 0.07 * (4 - g) * (glow / 10)) * opacity
          const width = 12 + g * 10 * (glow / 10)
          ctx.strokeStyle = g === 0 ? RAINBOW_COLORS[i]! : RAINBOW_COLORS[i]! + '25'
          ctx.globalAlpha = alpha
          ctx.lineWidth = width
          ctx.beginPath()
          ctx.moveTo(exitPoint.x, exitPoint.y)
          ctx.lineTo(endX, endY)
          ctx.stroke()
        }
        ctx.globalAlpha = 1
      }
    }

    drawVignette(ctx, W, H, 0.5)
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
      if ('glow' in newOpts) glow = newOpts.glow as number
      if ('beamInterval' in newOpts) beamInterval = newOpts.beamInterval as number
      if ('strictValidation' in newOpts) strictValidation = newOpts.strictValidation as boolean
      if ('dispersionScale' in newOpts) dispersionScale = newOpts.dispersionScale as number
    },
    resize,
  }
}
