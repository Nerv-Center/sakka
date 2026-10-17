import { ref, computed, onScopeDispose, type Ref, type ComputedRef } from 'vue'
import { StorePreviewResponse as StorePreviewResponseSchema } from '@/api/generated'
import { validateResponse } from '@/api/validate'
import type { StorePreviewResponse } from '@/api/types'
import { registerPreviewFrame, forgetPreviewFrame, previewBridgeScript } from './previewBridge'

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
   *  follows the admin's working mode; omit to use the parent's stored visitor
   *  preference. The in-preview theme toggle still flips it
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

/** True for the rejection fetch() produces when its AbortSignal fires — a
 *  deliberate supersede, not a real network/backend failure, so it must NOT
 *  fall through to the blob fallback. Duck-typed on `.name` rather than
 *  `instanceof DOMException`/`Error` since that prototype chain isn't
 *  consistent across browser/Node/test-DOM implementations. */
function isAbortError(err: unknown): boolean {
  return typeof err === 'object' && err !== null && (err as { name?: unknown }).name === 'AbortError'
}

export function buildPreviewDoc(doc: PreviewDoc, channel?: string): string {
  const { theme, body, bodyClass = '', bodyAttrs, headExtra = '', themeJs = true, title = 'Preview', mode } = doc
  const extraAttrs = bodyAttrs
    ? Object.entries(bodyAttrs).map(([k, v]) => ` ${k}="${escapeHtml(v)}"`).join('')
    : ''
  // Resolve storage in the parent: opaque preview documents cannot read it.
  // The explicit mode wins; only light/dark/null are embedded in the document.
  const forced = mode === 'light' || mode === 'dark' ? mode : null
  let visitorMode: string | null = null
  try { visitorMode = localStorage.getItem('theme') } catch { /* storage may be disabled */ }
  if (visitorMode !== 'light' && visitorMode !== 'dark') visitorMode = null
  const themeInit = `(()=>{var a=document.documentElement;var m=${JSON.stringify(forced)};var b=m||${JSON.stringify(visitorMode)};b&&a.setAttribute('data-theme',b)})()`
  return `<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>${escapeHtml(title)}</title>
  <link rel="stylesheet" href="/static/themes/${theme}/style.css?v=${previewVersion}">
  <script>${themeInit}</` + `script>
  ${channel ? `<script>${previewBridgeScript(channel, window.location.origin)}</` + 'script>' : ''}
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
 *  Mirrors FixturePreview's proven flow; blob fallback when the backend is down.
 *
 *  Overlapping calls are safe: render()/renderToken() share one back buffer, and
 *  callers (FixturePreview has no debounce; SectionsEditor bypasses its debounce
 *  on discrete picks) can fire calls faster than a render resolves. A monotonic
 *  `renderSeq` marks the latest call — a superseded call's in-flight fetch is
 *  aborted (and, if it still resolves anyway, its result is ignored), and its
 *  promise settles cleanly without flipping the front/back buffers, so no caller
 *  ever hangs and stale content never gets promoted over newer content. */
export function usePreviewFrame(refs: { a: Ref<HTMLIFrameElement | null>; b: Ref<HTMLIFrameElement | null> }): {
  render(doc: PreviewDoc): Promise<void>
  renderToken(token: string): Promise<void>
  frontIframe: ComputedRef<HTMLIFrameElement | null>
  frontIs: Ref<'A' | 'B'>
} {
  const frontIs = ref<'A' | 'B'>('A')
  const frontIframe = computed(() => (frontIs.value === 'A' ? refs.a.value : refs.b.value))
  const backIframe = computed(() => (frontIs.value === 'A' ? refs.b.value : refs.a.value))

  // Identifies the latest render()/renderToken() call. A stale call's onload
  // handler checks this before flipping buffers; a stale call's post-await
  // continuation checks this before ever touching `back.src`.
  let renderSeq = 0
  // The in-flight render()'s fetch controller — aborted when a newer render
  // starts so a slow/stuck backend request doesn't linger.
  let currentAbort: AbortController | null = null
  // The most recently assigned blob-fallback URL. Revoked once superseded (or
  // on scope dispose) so fallback renders don't leak one blob per call.
  let currentObjectUrl: string | null = null
  // Removal functions for still-pending ('load' not yet fired) listeners, so a
  // scope dispose mid-render removes them instead of leaving them dangling.
  const pendingListenerCleanups = new Set<() => void>()

  function revokeCurrentObjectUrl(): void {
    if (currentObjectUrl) {
      URL.revokeObjectURL(currentObjectUrl)
      currentObjectUrl = null
    }
  }

  function abortInFlight(): void {
    currentAbort?.abort()
    currentAbort = null
  }

  /** Resolves once `back` fires `load`. Each call registers its OWN listener
   *  (rather than clobbering a shared `back.onload`), so an earlier, superseded
   *  call's listener still fires and settles ITS OWN promise when the (single)
   *  load event lands for the winning navigation — it just skips the buffer
   *  flip because `seq` is no longer the latest. */
  function swapOnLoad(back: HTMLIFrameElement, seq: number): Promise<void> {
    return new Promise<void>((resolve) => {
      const handler = (): void => {
        pendingListenerCleanups.delete(cleanup)
        if (seq === renderSeq) {
          frontIs.value = frontIs.value === 'A' ? 'B' : 'A'
        }
        resolve()
      }
      const cleanup = (): void => back.removeEventListener('load', handler)
      pendingListenerCleanups.add(cleanup)
      back.addEventListener('load', handler, { once: true })
    })
  }

  async function render(doc: PreviewDoc): Promise<void> {
    const back = backIframe.value
    if (!back) return
    const seq = ++renderSeq
    abortInFlight()
    const controller = new AbortController()
    currentAbort = controller
    const channel = registerPreviewFrame(back)
    const html = buildPreviewDoc(doc, channel)
    try {
      const res = await fetch('/api/preview/html', {
        method: 'POST', credentials: 'include',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ html }),
        signal: controller.signal,
      })
      if (seq !== renderSeq) return             // superseded while the POST was in flight
      if (res.ok) {
        const json = await res.json()
        if (seq !== renderSeq) return           // superseded while parsing the response
        // A validation failure (dev: throws; prod: logs and continues with the
        // payload) is caught below like any other network hiccup and falls
        // through to the blob-URL fallback — the same graceful degradation a
        // fetch failure already gets.
        const { token } = validateResponse<StorePreviewResponse>(StorePreviewResponseSchema, json, '/preview/html')
        back.src = `/api/preview/html/${token}`
        await swapOnLoad(back, seq)
        return
      }
    } catch (err) {
      if (isAbortError(err)) return             // deliberately superseded — settle cleanly, no fallback
      /* fall through to the blob fallback */
    }
    if (seq !== renderSeq) return                // superseded before reaching the fallback
    const url = URL.createObjectURL(new Blob([html], { type: 'text/html' }))
    revokeCurrentObjectUrl()
    currentObjectUrl = url
    back.src = url
    await swapOnLoad(back, seq)
  }

  async function renderToken(token: string): Promise<void> {
    const back = backIframe.value
    if (!back) return
    const seq = ++renderSeq
    abortInFlight()
    forgetPreviewFrame(back)
    back.setAttribute('sandbox', 'allow-scripts')
    back.src = `/api/preview/html/${token}`
    await swapOnLoad(back, seq)
  }

  onScopeDispose(() => {
    abortInFlight()
    revokeCurrentObjectUrl()
    pendingListenerCleanups.forEach((cleanup) => cleanup())
    pendingListenerCleanups.clear()
    forgetPreviewFrame(refs.a.value)
    forgetPreviewFrame(refs.b.value)
  }, true)

  return { render, renderToken, frontIframe, frontIs }
}
