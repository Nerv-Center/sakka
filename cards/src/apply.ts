import type { CardStyleId, CardInstance } from './types'
import { GLASS_CSS } from './base/glass'
import { ROUNDED_CSS } from './base/rounded'
import { SOLID_CSS } from './base/solid'
import { SKETCH_CSS, SKETCH_SVG, SKETCH_CLIP_CSS } from './base/sketch'

/** Extra CSS injected per variant (on top of base) */
const VARIANT_CSS: Partial<Record<CardStyleId, string>> = {
  'glass-shimmer': `
    .sakka-card-cta {
      position: relative; overflow: hidden;
    }
    .sakka-card-cta::after {
      content: ''; position: absolute; top: 0; left: -100%; width: 50%; height: 100%;
      background: linear-gradient(90deg, transparent, rgba(255,255,255,0.12), transparent);
      animation: sakka-shimmer 3s ease-in-out infinite;
    }
    @keyframes sakka-shimmer {
      0%, 100% { left: -100%; }
      50% { left: 150%; }
    }
  `,
  'glass-frosted': `
    backdrop-filter: blur(40px) saturate(1.2);
    -webkit-backdrop-filter: blur(40px) saturate(1.2);
    background: color-mix(in srgb, var(--card-bg, var(--bg)) 90%, transparent);
  `,
  'glass-minimal': `
    backdrop-filter: blur(8px);
    -webkit-backdrop-filter: blur(8px);
    background: color-mix(in srgb, var(--card-bg, var(--bg)) 50%, transparent);
    border-color: color-mix(in srgb, var(--border) 20%, transparent);
  `,
  'rounded-prism': `
    .sakka-card-cta {
      border-image: linear-gradient(90deg, #ff0000, #ff8800, #ffff00, #00ff00, #0088ff, #8800ff) 1;
      border-width: 2px; border-style: solid;
      background: transparent;
    }
  `,
  'rounded-lava': `
    .sakka-card-cta {
      background: linear-gradient(135deg, var(--accent), color-mix(in srgb, var(--accent) 70%, #8b5cf6));
      border: none; color: #fff;
      position: relative; overflow: hidden;
    }
    .sakka-card-cta::after {
      content: ''; position: absolute; top: 0; left: -100%; width: 50%; height: 100%;
      background: linear-gradient(90deg, transparent, rgba(255,255,255,0.12), transparent);
      animation: sakka-shimmer 4s ease-in-out infinite;
    }
    @keyframes sakka-shimmer {
      0%, 100% { left: -100%; }
      50% { left: 150%; }
    }
    .sakka-card-logo {
      animation: sakka-breathe 4s ease-in-out infinite;
    }
    @keyframes sakka-breathe {
      0%, 100% { transform: scale(1); }
      50% { transform: scale(1.03); }
    }
  `,
  'solid-mondrian': `
    border-width: 4px;
    .sakka-card-logo {
      background: color-mix(in srgb, var(--accent) 80%, #cc2222) !important;
      border: 2px solid var(--fg);
    }
    .sakka-card-cta {
      background: color-mix(in srgb, var(--accent) 60%, #ddb200);
      border: 3px solid var(--fg); color: var(--fg);
    }
  `,
}

/** Map card style ID to its base CSS */
function getBaseCSS(id: CardStyleId): string {
  if (id.startsWith('glass')) return GLASS_CSS
  if (id.startsWith('rounded')) return ROUNDED_CSS
  if (id.startsWith('solid')) return SOLID_CSS
  if (id.startsWith('sketch')) return SKETCH_CSS
  return GLASS_CSS
}

/**
 * Apply a card style to an element.
 * Injects a <style> tag and optionally SVG elements for clip-paths.
 * Returns a CardInstance with a destroy() method to clean up.
 */
export function applyCardStyle(id: CardStyleId, el: HTMLElement): CardInstance {
  const cleanup: (() => void)[] = []

  // Inject base + variant CSS
  const baseCSS = getBaseCSS(id)
  const variantCSS = VARIANT_CSS[id] ?? ''

  const style = document.createElement('style')
  style.id = `sakka-card-${id}`
  style.textContent = `
    .sakka-card-${id} { ${baseCSS} }
    ${variantCSS}
  `
  document.head.appendChild(style)
  cleanup.push(() => style.remove())

  // Add class
  el.classList.add(`sakka-card-${id}`)
  cleanup.push(() => el.classList.remove(`sakka-card-${id}`))

  // Sketch cards need SVG injection for clip-paths
  if (id.startsWith('sketch')) {
    // Only inject SVG once
    if (!document.getElementById('sakka-card-sketch')) {
      const svgContainer = document.createElement('div')
      svgContainer.innerHTML = SKETCH_SVG
      const svg = svgContainer.firstElementChild as SVGElement
      document.body.appendChild(svg)
      cleanup.push(() => svg.remove())
    }

    // Apply clip-path
    el.style.clipPath = 'url(#sakka-card-sketch)'
    cleanup.push(() => { el.style.clipPath = '' })
  }

  return {
    destroy() {
      cleanup.forEach(fn => fn())
    },
  }
}
