/** Runs inside the opaque preview. Keep this function self-contained: its
 * compiled source is embedded in the generated document, without module imports. */
export function previewBridgeRuntime(channel: string, parentOrigin: string) {
  const selectors: Record<string, string> = {
    'max-width': '.sakka-content, .content-wrap', 'sticky-nav': '.sakka-site-header, .site-header',
    'grid-min-width': '.space-grid', 'post-width': '.post-body', toc: '.toc-float',
  }
  const styleIds: Record<string, string> = {
    visibility: 'sakka-visibility', 'sticky-nav': 'sakka-sticky-nav',
    'layout-toggles': 'sakka-layout-toggles', highlight: 'sakka-hl-style',
  }
  const isRecord = (v: unknown): v is Record<string, unknown> => typeof v === 'object' && v !== null && !Array.isArray(v)
  const strings = (value: unknown, apply: (key: string, value: string) => void) => {
    if (!isRecord(value)) return
    for (const [key, val] of Object.entries(value).slice(0, 512)) {
      if (typeof val === 'string' && val.length <= 65_536) apply(key, val)
    }
  }
  const elementStyles = (el: Element | null, value: unknown) => {
    if (!(el instanceof HTMLElement)) return
    strings(value, (key, val) => {
      if (/^(background-(color|image|size|position|repeat|attachment)|opacity|mix-blend-mode|z-index|left|top|width|transform)$/.test(key)) {
        el.style.setProperty(key, val)
      }
    })
  }
  window.addEventListener('message', event => {
    if (event.source !== window.parent || window.parent === window || event.origin !== parentOrigin) return
    const data: unknown = event.data
    if (!isRecord(data) || data.channel !== channel) return
    if (data.type === 'sakka:preview-patch' && isRecord(data.patch)) {
      const patch = data.patch
      const root = document.documentElement
      strings(patch.variables, (key, val) => { if (/^--[a-zA-Z0-9_-]+$/.test(key)) root.style.setProperty(key, val) })
      if (patch.mode === 'dark' || patch.mode === 'light') root.dataset.theme = patch.mode
      strings(patch.bodyData, (key, val) => { if (/^[a-z][a-z0-9-]*$/.test(key)) document.body?.setAttribute(`data-${key}`, val) })
      strings(patch.styles, (key, css) => {
        if (!Object.hasOwn(styleIds, key)) return
        const id = styleIds[key]!
        let style = document.getElementById(id)
        if (!style) { style = document.createElement('style'); style.id = id; document.head.appendChild(style) }
        style.textContent = css
      })
      elementStyles(document.querySelector('.sakka-page, .page-bg'), patch.background)
      if (Array.isArray(patch.decorations)) {
        const layers = document.querySelectorAll('.sakka-deco-container .sakka-deco-wallpaper, .sakka-deco-container .sakka-deco-floating')
        patch.decorations.slice(0, 128).forEach((styles, index) => elementStyles(layers[index] ?? null, styles))
      }
      if (Object.hasOwn(patch, 'highlight')) {
        document.querySelectorAll('[data-sakka-hl]').forEach(el => el.removeAttribute('data-sakka-hl'))
        if (typeof patch.highlight === 'string' && Object.hasOwn(selectors, patch.highlight)) {
          document.querySelectorAll(selectors[patch.highlight]!).forEach(el => el.setAttribute('data-sakka-hl', ''))
        }
      }
    } else if (data.type === 'sakka:preview-measure' && typeof data.requestId === 'string' && data.requestId.length < 100) {
      const requestId = data.requestId
      requestAnimationFrame(() => {
        const root = document.documentElement
        const grid = document.querySelector('.space-grid:not(.space-grid--minimal):not([data-layout]), .space-grid:not(.space-grid--minimal)[data-layout="cards"]')
        const tracks = grid ? getComputedStyle(grid).gridTemplateColumns : ''
        window.parent.postMessage({ type: 'sakka:preview-metrics', channel, requestId, metrics: {
          rootRem: parseFloat(getComputedStyle(root).fontSize) || 16,
          overflow: Math.max(0, root.scrollWidth - root.clientWidth),
          columns: tracks && tracks !== 'none' ? tracks.split(' ').length : null,
        } }, parentOrigin)
      })
    }
  })
}
