/** Set up a canvas with proper DPR and resize handling */
export function setupCanvas(
  canvas: HTMLCanvasElement,
  maxDpr = 1.5,
): { width: number; height: number; resize: () => void; cleanup: () => void } {
  let width = 0
  let height = 0

  function resize() {
    const dpr = Math.min(window.devicePixelRatio || 1, maxDpr)
    width = window.innerWidth
    height = window.innerHeight
    canvas.width = Math.floor(width * dpr)
    canvas.height = Math.floor(height * dpr)
    canvas.style.width = '100%'
    canvas.style.height = '100%'
  }

  resize()
  window.addEventListener('resize', resize)

  return {
    get width() { return width },
    get height() { return height },
    resize,
    cleanup: () => window.removeEventListener('resize', resize),
  }
}

/** Resolve a canvas from element or selector */
export function resolveCanvas(canvasOrSelector: HTMLCanvasElement | string): HTMLCanvasElement {
  if (typeof canvasOrSelector === 'string') {
    const el = document.querySelector(canvasOrSelector)
    if (!el || !(el instanceof HTMLCanvasElement)) {
      throw new Error(`sakka-effects: Canvas not found: ${canvasOrSelector}`)
    }
    return el
  }
  return canvasOrSelector
}

/** Seeded pseudo-random number generator */
export function srand(seed: number): () => number {
  let s = seed
  return () => {
    s = (s * 9301 + 49297) % 233280
    return s / 233280
  }
}
