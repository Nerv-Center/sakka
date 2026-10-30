/** Coalesces parser validation while the editing adapter advances verified literal input immediately. */
import { ref, shallowRef } from 'vue'
import { SyntaxClient, SyntaxClientError } from '../../editor/visual/syntax-client'
import type { SourceSession } from '../../editor/visual/document-types'
import type { Projection } from '../../editor/visual/types'
export function createDocumentProjection(session: SourceSession, client = new SyntaxClient(new Worker(new URL('../../editor/visual/syntax-worker.ts', import.meta.url), { type: 'module' }))) {
  const initial = session.snapshot()
  const projection = shallowRef<Projection>({ revision: initial.revision, byteLength: new TextEncoder().encode(initial.document.body).length, mode: 'source', nodes: [], diagnostics: [] })
  const error = ref(''), loading = ref(true)
  let disposed = false, running = false, queued = false, parsedRevision: number | undefined
  async function parse(change?: Parameters<Parameters<SourceSession['subscribe']>[0]>[0]) {
    if (disposed) return
    if (running) { queued = true; return }
    running = true
    const snapshot = session.snapshot()
    try {
      const result = change && parsedRevision === change.beforeRevision
        ? await client.apply(change.beforeRevision, change.revision, change.edits)
        : await client.open(snapshot.revision, snapshot.document.body)
      parsedRevision = result.revision
      if (!disposed && result.revision === session.snapshot().revision) { projection.value = result; error.value = '' }
    } catch (reason) {
      parsedRevision = undefined
      if (!disposed && !(reason instanceof SyntaxClientError && reason.code === 'stale_revision')) {
        error.value = 'Visual editing is unavailable. Open Typst to continue.'
        const latest = session.snapshot()
        projection.value = { revision: latest.revision, byteLength: new TextEncoder().encode(latest.document.body).length, mode: 'source', nodes: [], diagnostics: [] }
      }
    } finally {
      running = false; loading.value = false
      if (queued && !disposed) { queued = false; void parse() }
    }
  }
  const unsubscribe = session.subscribe(change => { void parse(change) })
  void parse()
  return { projection, error, loading, dispose() { disposed = true; unsubscribe(); client.destroy() } }
}