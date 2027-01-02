import { ref, computed, type Ref } from 'vue'
import { preview as apiPreview } from '@/api/client'
import { toErrorMessage } from '@/utils/error'
import { buildMediaLineMap, injectMediaLineAttrs } from '@/editor/mediaLineMap'
import { buildBlockMap, type SourceBlock } from '@/editor/blockMap'
import { PREVIEW_DATABASE, PREVIEW_STORE } from '@/editor/visual/recovery-purge'

// ── IndexedDB helpers ──────────────────────────────────────────────────

function openDB(): Promise<IDBDatabase> {
  return new Promise((resolve, reject) => {
    const req = indexedDB.open(PREVIEW_DATABASE, 1)
    req.onupgradeneeded = () => {
      req.result.createObjectStore(PREVIEW_STORE)
    }
    req.onsuccess = () => resolve(req.result)
    req.onerror = () => reject(req.error)
  })
}

async function idbGet(key: string): Promise<{ source: string; html: string } | undefined> {
  try {
    const db = await openDB()
    return new Promise((resolve) => {
      const tx = db.transaction(PREVIEW_STORE, 'readonly')
      tx.oncomplete = tx.onabort = () => db.close()
      const req = tx.objectStore(PREVIEW_STORE).get(key)
      req.onsuccess = () => resolve(req.result ?? undefined)
      req.onerror = () => resolve(undefined)
    })
  } catch { return undefined }
}

const MAX_CACHED_POSTS = 20

async function idbSet(key: string, value: { source: string; html: string }): Promise<void> {
  try {
    const db = await openDB()
    const tx = db.transaction(PREVIEW_STORE, 'readwrite')
    tx.oncomplete = tx.onabort = () => db.close()
    const store = tx.objectStore(PREVIEW_STORE)
    store.put(value, key)

    // Keep the cache bounded; key order is sufficient for a disposable cache.
    const countReq = store.count()
    countReq.onsuccess = () => {
      if (countReq.result > MAX_CACHED_POSTS) {
        const cursorReq = store.openCursor()
        let toDelete = countReq.result - MAX_CACHED_POSTS
        cursorReq.onsuccess = () => {
          const cursor = cursorReq.result
          if (cursor && toDelete > 0) {
            cursor.delete()
            toDelete--
            cursor.continue()
          }
        }
      }
    }
  } catch { /* quota / error — ignore */ }
}

async function idbDelete(key: string): Promise<void> {
  try {
    const db = await openDB()
    const tx = db.transaction(PREVIEW_STORE, 'readwrite')
    tx.oncomplete = tx.onabort = () => db.close()
    tx.objectStore(PREVIEW_STORE).delete(key)
  } catch { /* ignore */ }
}

async function idbClearAll(): Promise<void> {
  try {
    const db = await openDB()
    const tx = db.transaction(PREVIEW_STORE, 'readwrite')
    tx.oncomplete = tx.onabort = () => db.close()
    tx.objectStore(PREVIEW_STORE).clear()
  } catch { /* ignore */ }
}

/**
 * Clear every cached preview across all posts. Free-standing (no composable
 * instance required) so callers with no live editor context — e.g. the
 * editor settings page's "Clear all" cache action — can invoke it directly
 * instead of constructing a full useEditorPreview() instance just to reach
 * this one action.
 */
export function clearAllPreviewCaches(): Promise<void> {
  return idbClearAll()
}

// ── Preview composable ─────────────────────────────────────────────────

export function useEditorPreview(body: Ref<string>, showPreview: Ref<boolean>, cacheKey?: string) {
  const previewHtml = ref('')
  const previewBlocks = ref<SourceBlock[]>([])
  const previewStatus = ref<'idle' | 'compiling' | 'ok' | 'error'>('idle')
  let previewTimer: ReturnType<typeof setTimeout> | null = null

  let generation = 0
  let disposed = false

  /** A cached result is provisional; compilePreview always revalidates it. */
  async function loadPersistentCache() {
    if (!cacheKey || disposed) return
    const request = generation, source = body.value
    const cached = await idbGet(cacheKey)
    if (disposed || request !== generation || body.value !== source) return
    if (cached?.source === source) {
      previewHtml.value = cached.html
      previewBlocks.value = buildBlockMap(source)
      previewStatus.value = 'idle'
    }
  }

  const previewSrcdoc = computed(() =>
    `<!DOCTYPE html><html><head><meta charset="utf-8"><style>body{font-family:system-ui,sans-serif;padding:1.5rem;max-width:none;margin:0;line-height:1.6}img{max-width:100%}</style></head><body>${previewHtml.value}</body></html>`
  )

  function schedulePreview() {
    if (!showPreview.value || disposed) return
    generation++
    if (previewTimer) clearTimeout(previewTimer)
    previewTimer = setTimeout(() => compilePreview(), 400)
  }

  async function compilePreview() {
    if (disposed) return
    const request = ++generation
    const src = body.value
    const current = () => !disposed && request === generation && body.value === src
    if (!src.trim()) {
      previewHtml.value = '<p style="color:#999">Write something to see a preview...</p>'
      previewBlocks.value = []
      previewStatus.value = 'idle'
      return
    }

    previewStatus.value = 'compiling'
    try {
      const result = await apiPreview({ body: src })
      if (!current()) return
      const lineMap = buildMediaLineMap(src)
      const blocks = buildBlockMap(src)
      const html = injectMediaLineAttrs(result.html, lineMap, result.media_bases)
      previewHtml.value = html
      previewBlocks.value = blocks

      if (cacheKey) void idbSet(cacheKey, { source: src, html })
      previewStatus.value = 'ok'
    } catch (e: unknown) {
      if (!current()) return
      const msg = toErrorMessage(e, 'Preview failed')
        .replace(/&/g, '&amp;')
        .replace(/</g, '&lt;')
        .replace(/>/g, '&gt;')
      previewHtml.value = `<p style="color:#e53e3e">${msg}</p>`
      previewStatus.value = 'error'
    }
  }

  function clearCache() {
    if (cacheKey) idbDelete(cacheKey)
  }

  /** Clear all cached previews across all posts */
  function clearAllCaches() {
    clearAllPreviewCaches()
  }

  function cleanup() {
    disposed = true
    generation++
    if (previewTimer) clearTimeout(previewTimer)
  }

  return {
    previewHtml,
    previewBlocks,
    previewSrcdoc,
    previewStatus,
    schedulePreview,
    compilePreview,
    clearCache,
    clearAllCaches,
    loadPersistentCache,
    cleanup,
  }
}
