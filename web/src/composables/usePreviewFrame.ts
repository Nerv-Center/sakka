import { ref, computed, type Ref, type ComputedRef } from 'vue'

export interface PreviewDoc {
  theme: string
  body: string          // everything inside <body> EXCEPT the trailing theme.js
  bodyClass?: string
  /** Extra HTML attributes to emit on <body>. Values are HTML-escaped by
   *  buildPreviewDoc — pass raw values, do NOT pre-escape. Keys are trusted
   *  code-literal names (e.g. 'data-scope', 'data-density'). */
  bodyAttrs?: Record<string, string>
  headExtra?: string    // extra <style>/<link> the surface injects
  themeJs?: boolean      // append theme.js (default true)
  title?: string
  /** Force the previewed page into light/dark, authoritatively (beats the
   *  visitor's stored `theme`). Used by the portal editor so the preview
   *  follows the admin's working mode; omit to fall back to localStorage
   *  (a fresh-visitor default). The in-preview theme toggle still flips it
   *  live; the forced value re-asserts on the next render. */
  mode?: 'light' | 'dark'
}

// Module-stable cache-bust: the (large) theme stylesheet is fetched once per
// session, not re-downloaded on every render or component remount.
const previewVersion = Date.now()

function escapeHtml(s: string): string {
  return s
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
    .replace(/'/g, '&#39;')
}

export function buildPreviewDoc(doc: PreviewDoc): string {
  const { theme, body, bodyClass = '', bodyAttrs, headExtra = '', themeJs = true, title = 'Preview', mode } = doc
  const extraAttrs = bodyAttrs
    ? Object.entries(bodyAttrs).map(([k, v]) => ` ${k}="${escapeHtml(v)}"`).join('')
    : ''
  // Forced mode (trusted code-literal enum) wins; otherwise fall back to the
  // visitor's stored `theme`. JSON.stringify yields a safe "dark"/"light"/null.
  const forced = mode === 'light' || mode === 'dark' ? mode : null
  const themeInit = `(()=>{var a=document.documentElement;var m=${JSON.stringify(forced)};var b=m||localStorage.getItem('theme');b&&a.setAttribute('data-theme',b)})()`
  return `<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>${escapeHtml(title)}</title>
  <link rel="stylesheet" href="/static/themes/${theme}/style.css?v=${previewVersion}">
  <script>${themeInit}</` + `script>
  ${headExtra}
</head>
<body${bodyClass ? ` class="${escapeHtml(bodyClass)}"` : ''}${extraAttrs}>
${body}
${themeJs ? `<script src="/static/themes/${theme}/theme.js?v=${previewVersion}" defer></` + `script>` : ''}
</body>
</html>`
}

/** Double-buffered preview host: the caller supplies two iframe refs; structural
 *  renders build into the hidden (back) iframe, then swap on load (flash-free).
 *  Mirrors FixturePreview's proven flow; blob fallback when the backend is down. */
export function usePreviewFrame(refs: { a: Ref<HTMLIFrameElement | null>; b: Ref<HTMLIFrameElement | null> }): {
  render(doc: PreviewDoc): Promise<void>
  renderToken(token: string): Promise<void>
  frontIframe: ComputedRef<HTMLIFrameElement | null>
  frontIs: Ref<'A' | 'B'>
} {
  const frontIs = ref<'A' | 'B'>('A')
  const frontIframe = computed(() => (frontIs.value === 'A' ? refs.a.value : refs.b.value))
  const backIframe = computed(() => (frontIs.value === 'A' ? refs.b.value : refs.a.value))

  function swapOnLoad(back: HTMLIFrameElement): Promise<void> {
    return new Promise<void>((resolve) => {
      back.onload = () => {
        frontIs.value = frontIs.value === 'A' ? 'B' : 'A'
        back.onload = null
        resolve()
      }
    })
  }

  async function render(doc: PreviewDoc): Promise<void> {
    const back = backIframe.value
    if (!back) return
    const html = buildPreviewDoc(doc)
    try {
      const res = await fetch('/api/preview/html', {
        method: 'POST', credentials: 'include',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ html }),
      })
      if (res.ok) {
        const { token } = await res.json()
        const swapped = swapOnLoad(back)
        back.src = `/api/preview/html/${token}`
        await swapped
        return
      }
    } catch { /* fall through to blob */ }
    const swapped = swapOnLoad(back)
    back.src = URL.createObjectURL(new Blob([html], { type: 'text/html' }))
    await swapped
  }

  async function renderToken(token: string): Promise<void> {
    const back = backIframe.value
    if (!back) return
    const swapped = swapOnLoad(back)
    back.src = `/api/preview/html/${token}`
    await swapped
  }

  return { render, renderToken, frontIframe, frontIs }
}
