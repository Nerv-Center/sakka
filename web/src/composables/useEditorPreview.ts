import { ref, computed, type Ref } from 'vue'
import { preview as apiPreview } from '@/api/client'
import { toErrorMessage } from '@/utils/error'
import { buildMediaLineMap, injectMediaLineAttrs } from '@/editor/mediaLineMap'

export function useEditorPreview(body: Ref<string>, showPreview: Ref<boolean>) {
  const previewHtml = ref('')
  const previewStatus = ref<'idle' | 'compiling' | 'ok' | 'error'>('idle')
  let previewTimer: ReturnType<typeof setTimeout> | null = null

  // Cache: skip recompile if body hasn't changed since last successful compile
  let cachedBodyHash = ''
  let cachedHtml = ''

  function simpleHash(s: string): string {
    // Fast non-crypto hash — just needs to detect changes
    let h = 0
    for (let i = 0; i < s.length; i++) {
      h = ((h << 5) - h + s.charCodeAt(i)) | 0
    }
    return String(h)
  }

  const previewSrcdoc = computed(() =>
    `<!DOCTYPE html><html><head><meta charset="utf-8"><style>body{font-family:system-ui,sans-serif;padding:1.5rem;max-width:none;margin:0;line-height:1.6}img{max-width:100%}</style></head><body>${previewHtml.value}</body></html>`
  )

  function schedulePreview() {
    if (!showPreview.value) return
    if (previewTimer) clearTimeout(previewTimer)
    previewTimer = setTimeout(() => compilePreview(), 400)
  }

  async function compilePreview() {
    const src = body.value
    if (!src.trim()) {
      previewHtml.value = '<p style="color:#999">Write something to see a preview...</p>'
      previewStatus.value = 'idle'
      return
    }

    // Cache hit — use stored result
    const hash = simpleHash(src)
    if (hash === cachedBodyHash && cachedHtml) {
      previewHtml.value = cachedHtml
      previewStatus.value = 'ok'
      return
    }

    previewStatus.value = 'compiling'
    try {
      const result = await apiPreview({ body: src })
      const lineMap = buildMediaLineMap(src)
      const html = injectMediaLineAttrs(result.html, lineMap)
      previewHtml.value = html

      // Store in cache
      cachedBodyHash = hash
      cachedHtml = html
      previewStatus.value = 'ok'
    } catch (e: unknown) {
      const msg = toErrorMessage(e, 'Preview failed')
        .replace(/&/g, '&amp;')
        .replace(/</g, '&lt;')
        .replace(/>/g, '&gt;')
      previewHtml.value = `<p style="color:#e53e3e">${msg}</p>`
      previewStatus.value = 'error'
    }
  }

  function clearCache() {
    cachedBodyHash = ''
    cachedHtml = ''
  }

  function cleanup() {
    if (previewTimer) clearTimeout(previewTimer)
  }

  return {
    previewHtml,
    previewSrcdoc,
    previewStatus,
    schedulePreview,
    compilePreview,
    clearCache,
    cleanup,
  }
}
