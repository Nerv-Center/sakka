import { resolveCanvas } from '../core/canvas'
import type { MondrianOptions, EffectInstance } from '../types'

const COLORS = ['#cc2222', '#ddb200', '#2255aa']
const BG = '#f0ede6'
const LINE_COLOR = '#1a1a1a'
const LINE_WIDTH = 5
const MIN_RECT_SIZE = 40

interface BspNode {
  x: number
  y: number
  w: number
  h: number
  color: string | null
  children: [BspNode, BspNode] | null
  splitTime: number | null
}

function makeNode(x: number, y: number, w: number, h: number): BspNode {
  return { x, y, w, h, color: null, children: null, splitTime: null }
}

function canSplit(node: BspNode): boolean {
  if (node.children !== null) return false
  return node.w > MIN_RECT_SIZE * 1.5 || node.h > MIN_RECT_SIZE * 1.5
}

function getLeaves(node: BspNode): BspNode[] {
  if (!node.children) return [node]
  return [...getLeaves(node.children[0]), ...getLeaves(node.children[1])]
}

function rectCenter(r: BspNode): { x: number; y: number } {
  return { x: r.x + r.w / 2, y: r.y + r.h / 2 }
}

function rectDist(r1: BspNode, r2: BspNode): number {
  const c1 = rectCenter(r1), c2 = rectCenter(r2)
  return Math.sqrt((c1.x - c2.x) ** 2 + (c1.y - c2.y) ** 2)
}

export function createMondrian(opts: MondrianOptions): EffectInstance {
  const canvas = resolveCanvas(opts.canvas)
  const ctx = canvas.getContext('2d')!

  let W = 0, H = 0
  let animId = 0
  let speed = opts.speed ?? 5
  let minSplits = opts.minSplits ?? 15
  let maxSplitsOpt = opts.maxSplits ?? 25

  let nodes: BspNode[] = []
  let splitQueue: BspNode[] = []
  let startTime = 0
  let maxSplits = 0
  let maxPerColor = 2
  let colorsGuaranteed = false

  function resize() {
    W = window.innerWidth
    H = window.innerHeight
    canvas.width = W
    canvas.height = H
    restart()
  }

  function restart() {
    nodes = []
    splitQueue = []
    startTime = performance.now() / 1000
    colorsGuaranteed = false
    maxSplits = minSplits + Math.floor(Math.random() * (maxSplitsOpt - minSplits + 1))
    maxPerColor = maxSplits <= 17 ? (Math.random() < 0.5 ? 1 : 2) :
                  maxSplits <= 22 ? 2 : 3

    const root = makeNode(0, 0, W, H)
    nodes.push(root)
    splitQueue.push(root)
  }

  function splitNode(node: BspNode, time: number) {
    let horizontal: boolean
    if (node.h < MIN_RECT_SIZE * 1.5) horizontal = false
    else if (node.w < MIN_RECT_SIZE * 1.5) horizontal = true
    else if (node.w / node.h < 0.7) horizontal = true
    else if (node.h / node.w < 0.7) horizontal = false
    else horizontal = Math.random() > 0.5

    let splitT: number
    const roll = Math.random()
    if (roll < 0.25) {
      splitT = Math.random() < 0.5 ? 0.08 + Math.random() * 0.07 : 0.85 + Math.random() * 0.07
    } else if (roll < 0.5) {
      splitT = Math.random() < 0.5 ? 0.2 + Math.random() * 0.15 : 0.65 + Math.random() * 0.15
    } else {
      splitT = 0.3 + Math.random() * 0.4
    }

    const splitDim = horizontal ? node.h : node.w
    const minChild = MIN_RECT_SIZE * 0.5
    if (splitDim * splitT < minChild) splitT = minChild / splitDim
    if (splitDim * (1 - splitT) < minChild) splitT = 1 - minChild / splitDim

    let a: BspNode, b: BspNode
    if (horizontal) {
      const splitY = node.y + node.h * splitT
      a = makeNode(node.x, node.y, node.w, splitY - node.y)
      b = makeNode(node.x, splitY, node.w, node.y + node.h - splitY)
    } else {
      const splitX = node.x + node.w * splitT
      a = makeNode(node.x, node.y, splitX - node.x, node.h)
      b = makeNode(splitX, node.y, node.x + node.w - splitX, node.h)
    }

    // Transfer parent color to larger child on re-split
    if (node.color) {
      const largerChild = (a.w * a.h >= b.w * b.h) ? a : b
      largerChild.color = node.color
      node.color = null
      node.children = [a, b]
      node.splitTime = time
      nodes.push(a, b)
      if (canSplit(a)) splitQueue.push(a)
      if (canSplit(b)) splitQueue.push(b)
      return
    }

    // Assign colors using spatial rules
    const totalArea = W * H
    const screenDiag = Math.sqrt(W * W + H * H)
    const maxTotal = maxPerColor * 3

    for (const child of [a, b]) {
      node.children = [a, b]
      const allColored = getLeaves(nodes[0]!).filter(n => n.color)
      if (allColored.length >= maxTotal) { node.children = null; break }

      const sizeRatio = (child.w * child.h) / totalArea
      if (Math.random() < 0.06 + sizeRatio * 0.15) {
        const counts: Record<string, number> = {}
        for (const c of COLORS) counts[c] = allColored.filter(n => n.color === c).length
        const minCount = Math.min(...COLORS.map(c => counts[c] ?? 0))
        const candidates = COLORS.filter(c => {
          if ((counts[c] ?? 0) > minCount + 1 || (counts[c] ?? 0) >= maxPerColor) return false
          const sameColor = allColored.filter(n => n.color === c)
          for (const other of sameColor) {
            const dist = rectDist(child, other)
            const bigger = Math.max(sizeRatio, (other.w * other.h) / totalArea)
            if (bigger > 0.15 && dist < screenDiag * 0.6) return false
            if (bigger > 0.05 && dist < screenDiag * 0.3) return false
          }
          return true
        })
        if (candidates.length > 0) {
          child.color = candidates[Math.floor(Math.random() * candidates.length)]!
        }
      }
      node.children = null
    }

    node.children = [a, b]
    node.splitTime = time
    nodes.push(a, b)
    if (canSplit(a)) splitQueue.push(a)
    if (canSplit(b)) splitQueue.push(b)
  }

  function render() {
    const now = performance.now() / 1000
    const elapsed = now - startTime

    // Process split queue
    const splitInterval = 1.5 / speed
    const expectedSplits = Math.floor(elapsed / splitInterval)
    const currentSplits = nodes.length - 1

    if (splitQueue.length > 0 && currentSplits < expectedSplits * 2 && currentSplits < maxSplits) {
      let bestIdx = 0
      let bestArea = 0
      for (let i = 0; i < splitQueue.length; i++) {
        const area = splitQueue[i]!.w * splitQueue[i]!.h
        const score = area * (0.5 + Math.random())
        if (score > bestArea) { bestArea = score; bestIdx = i }
      }
      const node = splitQueue.splice(bestIdx, 1)[0]!
      if (canSplit(node)) {
        splitNode(node, elapsed)
      }
    }

    // Guarantee each color at least once
    if ((splitQueue.length === 0 || currentSplits >= maxSplits) && !colorsGuaranteed) {
      colorsGuaranteed = true
      const leaves = getLeaves(nodes[0]!)
      for (const color of COLORS) {
        if (leaves.some(n => n.color === color)) continue
        const uncolored = leaves.filter(n => !n.color)
        uncolored.sort((a, b) => (b.w * b.h) - (a.w * a.h))
        const pick = uncolored[Math.floor(Math.random() * Math.min(3, uncolored.length))]
        if (pick) pick.color = color
      }
    }

    // Clear
    ctx.fillStyle = BG
    ctx.fillRect(0, 0, W, H)

    // Draw leaf colors
    const allLeaves = getLeaves(nodes[0]!)
    for (const leaf of allLeaves) {
      if (leaf.color) {
        ctx.fillStyle = leaf.color
        ctx.fillRect(leaf.x + LINE_WIDTH / 2, leaf.y + LINE_WIDTH / 2,
                     leaf.w - LINE_WIDTH, leaf.h - LINE_WIDTH)
      }
    }

    // Draw split lines with animation
    for (const node of nodes) {
      if (node.children && node.splitTime !== null) {
        const lineElapsed = elapsed - node.splitTime
        const lineProgress = Math.min(1, lineElapsed * speed * 1.5)
        const a = node.children[0]!
        const b = node.children[1]!
        const isHorizontal = a.x === b.x

        ctx.strokeStyle = LINE_COLOR
        ctx.lineWidth = LINE_WIDTH

        if (isHorizontal) {
          const lineY = b.y
          const lineLen = node.w * lineProgress
          ctx.beginPath()
          ctx.moveTo(node.x, lineY)
          ctx.lineTo(node.x + lineLen, lineY)
          ctx.stroke()
        } else {
          const lineX = b.x
          const lineLen = node.h * lineProgress
          ctx.beginPath()
          ctx.moveTo(lineX, node.y)
          ctx.lineTo(lineX, node.y + lineLen)
          ctx.stroke()
        }
      }
    }

    // Outer border
    ctx.strokeStyle = LINE_COLOR
    ctx.lineWidth = LINE_WIDTH * 2
    ctx.strokeRect(0, 0, W, H)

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
      if ('minSplits' in newOpts) minSplits = newOpts.minSplits as number
      if ('maxSplits' in newOpts) maxSplitsOpt = newOpts.maxSplits as number
      if ('cardStyle' in newOpts) { /* card style is CSS-level, no canvas impact */ }
    },
    resize,
  }
}
