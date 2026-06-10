/**
 * Ground alignment debugger for Pappi-style effects.
 * Draws red dots (ground line), cyan dots (element bottom), yellow lines (gap).
 */

interface GroundDebugElement {
  el: HTMLElement | SVGElement
  _centerX: number
}

let debugActive = false

export function enableGroundDebug(): void { debugActive = true }
export function disableGroundDebug(): void { debugActive = false; clearGroundDebug() }
export function isGroundDebugActive(): boolean { return debugActive }

export function clearGroundDebug(): void {
  document.querySelectorAll('.sakka-debug-ground').forEach(el => el.remove())
}

export function debugGround(
  elements: GroundDebugElement[],
  groundYAt: (screenX: number) => number,
): void {
  if (!debugActive) return
  clearGroundDebug()

  const viewH = window.innerHeight

  requestAnimationFrame(() => {
    const gaps: number[] = []

    for (let j = 0; j < elements.length; j++) {
      const h = elements[j]!
      const cx = h._centerX
      if (cx == null) continue

      const groundY = groundYAt(cx)

      const bodyPath = h.el.querySelector('path')
      if (!bodyPath) continue
      const pathRect = (bodyPath as SVGPathElement).getBoundingClientRect()
      const bodyVisualBottom = viewH - pathRect.bottom

      const gap = bodyVisualBottom - groundY
      gaps.push(gap)

      // Red dot = ground line position
      const dot = document.createElement('div')
      dot.className = 'sakka-debug-ground'
      dot.style.cssText = `position:fixed; left:${cx - 3}px; bottom:${groundY - 3}px; width:6px; height:6px; background:red; border-radius:50%; z-index:99; pointer-events:none;`
      document.body.appendChild(dot)

      // Cyan dot = actual visual bottom
      const dot2 = document.createElement('div')
      dot2.className = 'sakka-debug-ground'
      dot2.style.cssText = `position:fixed; left:${cx - 3}px; bottom:${bodyVisualBottom - 3}px; width:6px; height:6px; background:cyan; border-radius:50%; z-index:99; pointer-events:none;`
      document.body.appendChild(dot2)

      // Yellow line connecting them
      const lineH = Math.abs(gap)
      const lineBottom = Math.min(groundY, bodyVisualBottom)
      if (lineH > 1) {
        const line = document.createElement('div')
        line.className = 'sakka-debug-ground'
        line.style.cssText = `position:fixed; left:${cx}px; bottom:${lineBottom}px; width:1px; height:${lineH}px; background:yellow; z-index:98; pointer-events:none;`
        document.body.appendChild(line)
      }
    }

    // Summary
    if (gaps.length > 0) {
      const maxGap = Math.max(...gaps)
      const minGap = Math.min(...gaps)
      const avgGap = gaps.reduce((a, b) => a + b, 0) / gaps.length
      console.log(
        `[sakka-effects/debug] Ground: min=${Math.round(minGap)}px max=${Math.round(maxGap)}px avg=${Math.round(avgGap)}px (positive=floating, negative=buried)`,
      )
    }
  })
}
