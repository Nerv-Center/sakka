import { ref, computed, type Ref } from 'vue'
import { preview as apiPreview } from '@/api/client'
import { toErrorMessage } from '@/utils/error'
import { buildMediaLineMap, injectMediaLineAttrs } from '@/editor/mediaLineMap'
import { buildBlockMap, type SourceBlock } from '@/editor/blockMap'

const DB_NAME = 'sakka-preview-cache'
const STORE_NAME = 'previews'

// ── IndexedDB helpers ──────────────────────────────────────────────────

function openDB(): Promise<IDBDatabase> {
  return new Promise((resolve, reject) => {
    const req = indexedDB.open(DB_NAME, 1)
    req.onupgradeneeded = () => {
      req.result.createObjectStore(STORE_NAME)
    }
    req.onsuccess = () => resolve(req.result)
    req.onerror = () => reject(req.error)
  })
}

async function idbGet(key: string): Promise<{ hash: string; html: string } | undefined> {
  try {
    const db = await openDB()
    return new Promise((resolve) => {
      const tx = db.transaction(STORE_NAME, 'readonly')
      const req = tx.objectStore(STORE_NAME).get(key)
      req.onsuccess = () => resolve(req.result ?? undefined)
      req.onerror = () => resolve(undefined)
    })
  } catch { return undefined }
}

const MAX_CACHED_POSTS = 20

async function idbSet(key: string, value: { hash: string; html: string }): Promise<void> {
  try {
    const db = await openDB()
    const tx = db.transaction(STORE_NAME, 'readwrite')
    const store = tx.objectStore(STORE_NAME)
    store.put(value, key)

    // Evict oldest entries if over the cap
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
    const tx = db.transaction(STORE_NAME, 'readwrite')
    tx.objectStore(STORE_NAME).delete(key)
  } catch { /* ignore */ }
}

async function idbClearAll(): Promise<void> {
  try {
    const db = await openDB()
    const tx = db.transaction(STORE_NAME, 'readwrite')
    tx.objectStore(STORE_NAME).clear()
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

  let cachedBodyHash = ''
  let cachedHtml = ''

  function simpleHash(s: string): string {
    let h = 0
    for (let i = 0; i < s.length; i++) {
      h = ((h << 5) - h + s.charCodeAt(i)) | 0
    }
    return String(h)
  }

  /** Load persistent cache from IndexedDB. Call after body is loaded. */
  async function loadPersistentCache() {
    if (!cacheKey) return
    const cached = await idbGet(cacheKey)
    if (!cached) return

    cachedBodyHash = cached.hash
    cachedHtml = cached.html

    // If the body hasn't changed, show cached preview immediately
    const currentHash = simpleHash(body.value)
    if (currentHash === cachedBodyHash && cachedHtml) {
      previewHtml.value = cachedHtml
      previewBlocks.value = buildBlockMap(body.value)
      previewStatus.value = 'ok'
    }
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

    const hash = simpleHash(src)
    if (hash === cachedBodyHash && cachedHtml) {
      previewHtml.value = cachedHtml
      previewBlocks.value = buildBlockMap(src)
      previewStatus.value = 'ok'
      return
    }

    previewStatus.value = 'compiling'
    try {
      const result = await apiPreview({ body: src })
      const lineMap = buildMediaLineMap(src)
      const blocks = buildBlockMap(src)
      const html = injectMediaLineAttrs(result.html, lineMap)
      previewHtml.value = html
      previewBlocks.value = blocks

      cachedBodyHash = hash
      cachedHtml = html
      if (cacheKey) idbSet(cacheKey, { hash, html })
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
    if (cacheKey) idbDelete(cacheKey)
  }

  /** Clear all cached previews across all posts */
  function clearAllCaches() {
    cachedBodyHash = ''
    cachedHtml = ''
    clearAllPreviewCaches()
  }

  function cleanup() {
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
