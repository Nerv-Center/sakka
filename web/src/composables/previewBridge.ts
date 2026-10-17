import { previewBridgeRuntime } from './previewBridgeRuntime'

export type PreviewHighlight = 'max-width' | 'sticky-nav' | 'grid-min-width' | 'post-width' | 'toc'
export type PreviewStyle = 'visibility' | 'sticky-nav' | 'layout-toggles' | 'highlight'
export interface PreviewPatch {
  variables?: Record<string, string>
  mode?: 'light' | 'dark'
  bodyData?: Record<string, string>
  styles?: Partial<Record<PreviewStyle, string>>
  background?: Record<string, string>
  decorations?: Record<string, string>[]
  highlight?: PreviewHighlight | null
}
export interface PreviewMetrics { rootRem: number; overflow: number; columns: number | null }

const channels = new WeakMap<HTMLIFrameElement, string>()

/** A new document receives a new channel, so replies from the old document expire. */
export function registerPreviewFrame(frame: HTMLIFrameElement): string {
  const channel = crypto.randomUUID()
  channels.set(frame, channel)
  frame.setAttribute('sandbox', 'allow-scripts')
  return channel
}

export function forgetPreviewFrame(frame: HTMLIFrameElement | null) {
  if (frame) channels.delete(frame)
}

export function previewBridgeScript(channel: string, parentOrigin: string): string {
  // Only trusted generated identifiers enter script source; controls travel as
  // structured messages, never interpolated JavaScript.
  const args = JSON.stringify([channel, parentOrigin]).replace(/</g, '\\u003c')
  return `(${previewBridgeRuntime.toString()})(...${args})`
}

export function patchPreview(frame: HTMLIFrameElement | null | undefined, patch: PreviewPatch) {
  const channel = frame && channels.get(frame)
  if (channel) frame?.contentWindow?.postMessage({ type: 'sakka:preview-patch', channel, patch }, '*')
}

/** Reads only bounded display metrics. No preview message can call a parent API. */
export function measurePreviewFrame(frame: HTMLIFrameElement | null | undefined): Promise<PreviewMetrics | null> {
  const channel = frame && channels.get(frame)
  const source = frame?.contentWindow
  if (!frame || !source || !channel) return Promise.resolve(null)
  const requestId = crypto.randomUUID()
  return new Promise(resolve => {
    const finish = (metrics: PreviewMetrics | null) => {
      window.removeEventListener('message', receive)
      clearTimeout(timer)
      resolve(metrics)
    }
    const receive = (event: MessageEvent) => {
      if (event.source !== source || event.origin !== 'null' || channels.get(frame) !== channel) return
      const data = event.data
      if (!data || data.type !== 'sakka:preview-metrics' || data.channel !== channel || data.requestId !== requestId) return
      const m = data.metrics
      if (!m || !Number.isFinite(m.rootRem) || m.rootRem <= 0 || m.rootRem > 1000
        || !Number.isFinite(m.overflow) || m.overflow < 0 || m.overflow > 10_000_000
        || (m.columns !== null && (!Number.isInteger(m.columns) || m.columns < 0 || m.columns > 10_000))) return
      finish({ rootRem: m.rootRem, overflow: m.overflow, columns: m.columns })
    }
    const timer = setTimeout(() => finish(null), 1500)
    window.addEventListener('message', receive)
    source.postMessage({ type: 'sakka:preview-measure', channel, requestId }, '*')
  })
}
