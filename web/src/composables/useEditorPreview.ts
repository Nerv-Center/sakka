import { ref, computed, type Ref } from 'vue'
import { preview as apiPreview } from '@/api/client'
import { toErrorMessage } from '@/utils/error'

export function useEditorPreview(body: Ref<string>, showPreview: Ref<boolean>) {
  const previewHtml = ref('')
  const previewStatus = ref<'idle' | 'compiling' | 'ok' | 'error'>('idle')
  let previewTimer: ReturnType<typeof setTimeout> | null = null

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

    previewStatus.value = 'compiling'
    try {
      const result = await apiPreview({ body: src })
      previewHtml.value = result.html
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

  function cleanup() {
    if (previewTimer) clearTimeout(previewTimer)
  }

  return {
    previewHtml,
    previewSrcdoc,
    previewStatus,
    schedulePreview,
    compilePreview,
    cleanup,
  }
}
