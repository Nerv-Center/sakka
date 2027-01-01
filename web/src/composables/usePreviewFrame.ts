import { ref, computed, onScopeDispose, type Ref, type ComputedRef } from 'vue'
import { StorePreviewResponse as StorePreviewResponseSchema } from '@/api/generated'
import { validateResponse } from '@/api/validate'
import { apiFetch } from '@/api/http-request'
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

export type PreviewStatus = 'idle' | 'loading' | 'ready' | 'error'
export type PreviewResult = 'loaded' | 'failed' | 'superseded'
type Prepare<T> = T | ((signal: AbortSignal) => Promise<T>)
const RENDER_TIMEOUT_MS = 15_000

/** Keep the visible document until its replacement reports readiness from an
 * opaque frame. One generation owns preparation, navigation and cancellation. */
export function usePreviewFrame(refs: { a: Ref<HTMLIFrameElement | null>; b: Ref<HTMLIFrameElement | null> }): {
  render(doc: Prepare<PreviewDoc>): Promise<PreviewResult>
  renderToken(token: Prepare<string>): Promise<PreviewResult>
  frontIframe: ComputedRef<HTMLIFrameElement | null>
  frontIs: Ref<'A' | 'B'>
  status: Ref<PreviewStatus>
  hasPreview: Ref<boolean>
} {
  const frontIs = ref<'A' | 'B'>('A')
  const frontIframe = computed(() => frontIs.value === 'A' ? refs.a.value : refs.b.value)
  const status = ref<PreviewStatus>('idle')
  const hasPreview = ref(false)
  let cancel: (() => void) | undefined
  let disposed = false

  function navigate(prepare: (signal: AbortSignal, channel: string) => Promise<string>): Promise<PreviewResult> {
    cancel?.()
    if (disposed) return Promise.resolve('superseded')
    const back = frontIs.value === 'A' ? refs.b.value : refs.a.value
    if (!back) { status.value = 'error'; return Promise.resolve('failed') }
    status.value = 'loading'
    const channel = registerPreviewFrame(back)
    const controller = new AbortController()
    return new Promise(resolve => {
      let settled = false
      let navigated = false
      const finish = (result: PreviewResult): void => {
        if (settled) return
        settled = true
        clearTimeout(deadline)
        window.removeEventListener('message', onReady)
        controller.abort()
        cancel = undefined
        if (result === 'loaded') {
          frontIs.value = frontIs.value === 'A' ? 'B' : 'A'
          hasPreview.value = true
          status.value = 'ready'
        } else {
          forgetPreviewFrame(back)
          if (navigated) back.removeAttribute('src')
          if (result === 'failed') status.value = 'error'
        }
        resolve(result)
      }
      const onReady = (event: MessageEvent): void => {
        if (!navigated || !back.contentWindow || event.source !== back.contentWindow || event.origin !== 'null') return
        const data: unknown = event.data
        if (typeof data !== 'object' || data === null || !('type' in data) || !('channel' in data)) return
        if (data.type === 'sakka:preview-ready' && data.channel === channel) finish('loaded')
      }
      const deadline = setTimeout(() => finish('failed'), RENDER_TIMEOUT_MS)
      cancel = () => finish('superseded')
      window.addEventListener('message', onReady)
      void (async () => {
        try {
          const token = await prepare(controller.signal, channel)
          if (settled) return
          // Production response validation logs drift; never trust it as a URL.
          if (typeof token !== 'string' || !/^[A-Za-z0-9_-]{1,128}$/.test(token)) throw new Error('Invalid preview token')
          navigated = true
          back.src = `/api/preview/html/${token}#sakka-preview-channel=${channel}`
        } catch {
          finish('failed')
        }
      })()
    })
  }

  function render(doc: Prepare<PreviewDoc>): Promise<PreviewResult> {
    return navigate(async (signal, channel) => {
      const prepared = typeof doc === 'function' ? await doc(signal) : doc
      signal.throwIfAborted()
      const res = await apiFetch('/preview/html', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ html: buildPreviewDoc(prepared, channel), theme: prepared.theme }), signal,
      })
      if (!res.ok) throw new Error(`Preview storage failed: ${res.status}`)
      const json: unknown = await res.json()
      return validateResponse<StorePreviewResponse>(StorePreviewResponseSchema, json, '/preview/html').token
    })
  }

  function renderToken(token: Prepare<string>): Promise<PreviewResult> {
    return navigate(async signal => typeof token === 'function' ? token(signal) : token)
  }

  onScopeDispose(() => {
    disposed = true
    cancel?.()
    forgetPreviewFrame(refs.a.value)
    forgetPreviewFrame(refs.b.value)
  }, true)

  return { render, renderToken, frontIframe, frontIs, status, hasPreview }
}
