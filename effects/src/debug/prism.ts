/**
 * Prism refraction debugger.
 * Draws entry point (red), exit point (green), normals (cyan/magenta),
 * internal beam (yellow), and angle values as text overlay.
 */

interface PrismBeam {
  beamAngle: number
  [key: string]: unknown
}

interface Point { x: number; y: number }

let debugActive = false

export function enablePrismDebug(): void { debugActive = true }
export function disablePrismDebug(): void { debugActive = false }
export function isPrismDebugActive(): boolean { return debugActive }

export function debugPrism(
  ctx: CanvasRenderingContext2D,
  beam: PrismBeam,
  entryPoint: Point,
  entryNx: number,
  entryNy: number,
  entryNormalAngle: number,
  exitNx: number,
  exitNy: number,
  exitNormalAngle: number,
  apex: Point,
  exitVertex: Point,
  snellRefract: (angle: number, n1: number, n2: number) => number | null,
  elapsed: number,
  opacity: number,
): void {
  if (!debugActive) return

  const exitDx = exitVertex.x - apex.x
  const exitDy = exitVertex.y - apex.y

  // Entry point (red dot)
  ctx.fillStyle = 'red'
  ctx.beginPath()
  ctx.arc(entryPoint.x, entryPoint.y, 5, 0, Math.PI * 2)
  ctx.fill()

  // Entry outward normal (cyan line)
  ctx.strokeStyle = 'cyan'
  ctx.lineWidth = 1.5
  ctx.beginPath()
  ctx.moveTo(entryPoint.x, entryPoint.y)
  ctx.lineTo(entryPoint.x + entryNx * 50, entryPoint.y + entryNy * 50)
  ctx.stroke()

  // Exit outward normal at midpoint (magenta line)
  if (exitNx !== 0 || exitNy !== 0) {
    const rmx = (apex.x + exitVertex.x) / 2
    const rmy = (apex.y + exitVertex.y) / 2
    ctx.strokeStyle = 'magenta'
    ctx.beginPath()
    ctx.moveTo(rmx, rmy)
    ctx.lineTo(rmx + exitNx * 50, rmy + exitNy * 50)
    ctx.stroke()
  }

  // Internal beam (yellow)
  const inward = entryNormalAngle + Math.PI
  let inc = beam.beamAngle - inward
  while (inc > Math.PI) inc -= 2 * Math.PI
  while (inc < -Math.PI) inc += 2 * Math.PI
  const ref = snellRefract(inc, 1.0, 1.345)

  if (ref !== null) {
    const intA = inward + ref
    ctx.strokeStyle = 'yellow'
    ctx.lineWidth = 1.5
    ctx.beginPath()
    ctx.moveTo(entryPoint.x, entryPoint.y)
    ctx.lineTo(entryPoint.x + Math.cos(intA) * 400, entryPoint.y + Math.sin(intA) * 400)
    ctx.stroke()

    // Exit point (green dot) — intersect with exit face
    const intDx = Math.cos(intA)
    const intDy = Math.sin(intA)
    const denom = intDx * exitDy - intDy * exitDx
    if (Math.abs(denom) > 0.001) {
      const tHit = ((apex.x - entryPoint.x) * exitDy - (apex.y - entryPoint.y) * exitDx) / denom
      const sHit = ((apex.x - entryPoint.x) * intDy - (apex.y - entryPoint.y) * intDx) / denom
      if (tHit > 0 && sHit > 0 && sHit < 1) {
        const exitPt = { x: entryPoint.x + intDx * tHit, y: entryPoint.y + intDy * tHit }
        ctx.fillStyle = 'lime'
        ctx.beginPath()
        ctx.arc(exitPt.x, exitPt.y, 4, 0, Math.PI * 2)
        ctx.fill()
      }
    }

    // Text overlay
    const incDeg = (inc * 180 / Math.PI).toFixed(1)
    const refDeg = (ref * 180 / Math.PI).toFixed(1)
    const beamDeg = (beam.beamAngle * 180 / Math.PI).toFixed(1)
    ctx.fillStyle = 'white'
    ctx.font = '13px monospace'
    ctx.fillText(
      `beam=${beamDeg}° inc=${incDeg}° ref=${refDeg}° t=${elapsed.toFixed(1)}s α=${opacity.toFixed(2)}`,
      10, 20,
    )
  }
}
