import { ref, computed, type Ref, type ComputedRef } from 'vue'

export interface PreviewDoc {
  theme: string
  body: string          // everything inside <body> EXCEPT the trailing theme.js
  bodyClass?: string
  headExtra?: string    // extra <style>/<link> the surface injects
  themeJs?: boolean      // append theme.js (default true)
  title?: string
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
  const { theme, body, bodyClass = '', headExtra = '', themeJs = true, title = 'Preview' } = doc
  return `<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>${escapeHtml(title)}</title>
  <link rel="stylesheet" href="/static/themes/${theme}/style.css?v=${previewVersion}">
  <script>(()=>{var a=document.documentElement;var b=localStorage.getItem('theme');b&&a.setAttribute('data-theme',b)})()</` + `script>
  ${headExtra}
</head>
<body${bodyClass ? ` class="${escapeHtml(bodyClass)}"` : ''}>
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

  return { render, frontIframe, frontIs }
}
