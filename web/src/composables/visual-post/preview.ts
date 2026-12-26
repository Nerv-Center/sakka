/** Whole-document compilation is asynchronous; stale source or dependencies never replace current output. */
import { computed, shallowRef } from 'vue'
import { getDocumentPreviewContext, previewPostDocument } from '../../api/post-documents'
import type { SourceSession } from '../../editor/visual/document-types'
import type { SourceTarget } from '../../editor/visual/recovery'
import type { PreviewState } from '../../editor/visual/tiptap-presentation'
import { toErrorMessage } from '../../utils/error'
import type { Gate } from './session-gate'
/** How long to wait before asking again for a page the server had no free slot for. */
const PAGE_RETRY_MS = 1000
/**
 * With `page`, it also asks for the page in the site's look: always for a saved post, for a new draft only once `category()` names one.
 * While `allowed()` is false nothing is requested, and the last output stays; `invalidate()` compiles again once it is true.
 * Every request passes `gate`.
 * A page left out because the server was busy is asked for once more, unless the answer is outdated by then.
 * When that second request fails, the preview stays as it was.
 */
export function createDocumentPreview(options: { session: SourceSession; space: string; target(): SourceTarget; page?: boolean; category?(): string; allowed?(): boolean;
  context?: typeof getDocumentPreviewContext; request?: typeof previewPostDocument; gate: Gate }) {
  const gate = options.gate
  const state = shallowRef<PreviewState>({ status: 'idle' })
  const html = computed(() => state.value.status === 'idle' ? '' : state.value.lastGood?.html ?? '')
  // The page address of the last compile that returned html while the preview was open; cleared when it closes, since the address expires.
  const pageUrl = shallowRef(''), frame = computed(() => pageUrl.value)
  let enabled = false, disposed = false, epoch = 0, fingerprint: string | undefined
  let timer: ReturnType<typeof setTimeout> | undefined, abort: AbortController | undefined
  function invalidate() {
    epoch++; abort?.abort()
    if (timer !== undefined) clearTimeout(timer)
    if (state.value.status !== 'idle') state.value = { ...state.value, status: 'stale' }
    if (enabled) timer = setTimeout(() => { void compile() }, 400)
  }
  const unsubscribe = options.session.subscribe(invalidate)
  const compile = () => run(true)
  async function run(retryPage: boolean): Promise<void> {
    if (disposed || options.allowed?.() === false) return
    if (timer !== undefined) clearTimeout(timer)
    abort?.abort(); abort = new AbortController()
    const signal = abort.signal, generation = ++epoch, snapshot = options.session.snapshot(), target = structuredClone(options.target())
    const before = state.value
    const lastGood = state.value.status === 'idle' ? undefined : state.value.lastGood
    const category = target.kind === 'draft' ? options.category?.() ?? '' : ''
    const page = options.page === true && (target.kind === 'post' || category !== '')
      ? { page: true, ...(target.kind === 'draft' ? { category } : {}) } : {}
    const current = () => !disposed && generation === epoch && options.session.snapshot().revision === snapshot.revision
      && JSON.stringify(options.target()) === JSON.stringify(target)
    let key = ''
    state.value = { status: 'loading', revision: snapshot.revision, dependencyKey: key, lastGood }
    try {
      for (let attempt = 0; attempt < 2; attempt++) {
        fingerprint ??= (await gate(() => (options.context ?? getDocumentPreviewContext)(options.space, signal))).dependencyFingerprint
        if (!current()) return
        const bytes = new TextEncoder().encode(JSON.stringify([fingerprint, snapshot.document]))
        const digest = await crypto.subtle.digest('SHA-256', bytes)
        key = Array.from(new Uint8Array(digest), byte => byte.toString(16).padStart(2, '0')).join('')
        if (!current()) return
        state.value = { status: 'loading', revision: snapshot.revision, dependencyKey: key, lastGood }
        const result = await gate(() => (options.request ?? previewPostDocument)(options.space, target, { document: snapshot.document, localRevision: snapshot.revision, dependencyKey: key, ...page }, signal))
        if (!current()) return
        if (result.localRevision !== snapshot.revision || result.dependencyKey !== key) throw new Error('Preview response did not match this article.')
        if (result.dependencyFingerprint !== fingerprint) { fingerprint = undefined; continue }
        if (!retryPage && result.html === null) { state.value = before; return }
        const diagnostics = result.diagnostics.map(diagnostic => ({ ...diagnostic, range: { from: 0, to: 0 } }))
        // A closed preview keeps no address: it may have expired by the next open.
        if (result.html !== null) pageUrl.value = enabled ? result.pageUrl ?? '' : ''
        state.value = result.html === null ? { status: 'error', revision: snapshot.revision, dependencyKey: key, lastGood, diagnostics }
          : { status: 'current', revision: snapshot.revision, dependencyKey: key, lastGood: { revision: snapshot.revision, dependencyKey: key, html: result.html }, diagnostics }
        if (retryPage && enabled && result.pageBusy) timer = setTimeout(() => { if (current()) void run(false) }, PAGE_RETRY_MS)
        return
      }
      throw new Error('Preview dependencies changed. Try again.')
    } catch (error) {
      if (!current()) return
      state.value = !retryPage ? before : { status: 'error', revision: snapshot.revision, dependencyKey: key, lastGood,
        diagnostics: [{ range: { from: 0, to: 0 }, message: toErrorMessage(error) }] }
    }
  }
  return { state, html, frame, compile, invalidate,
    setEnabled(value: boolean) { enabled = value; if (value) invalidate(); else { pageUrl.value = ''; if (timer !== undefined) clearTimeout(timer) } },
    dispose() { disposed = true; epoch++; pageUrl.value = ''; unsubscribe(); abort?.abort(); if (timer !== undefined) clearTimeout(timer) } }
}