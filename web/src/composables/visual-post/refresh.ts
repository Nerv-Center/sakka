/** Candidate fetches are scoped to one editor lifetime; stale acceptance requires another user action. */
import { shallowRef } from 'vue'
import { fetchTableSnapshot } from '../../api/table-sources'
import { acceptRefresh, beginRefresh, type RefreshFlight, type SnapshotCandidate } from '../../editor/visual/table-bindings'
import type { RawSelection, SourceSession } from '../../editor/visual/document-types'
import type { SourceTarget } from '../../editor/visual/recovery'
import { toErrorMessage } from '../../utils/error'
import type { TableRefreshState } from '../../editor/visual/tiptap-table-view'
import { openGate, type Gate } from './session-gate'
/** Every fetch passes `gate`. */
export function createTableRefresh(options: { session: SourceSession; space: string; target(): SourceTarget; composing(): boolean; selection(): RawSelection; fetch?: typeof fetchTableSnapshot; gate?: Gate }) {
  const states = shallowRef<Record<string, TableRefreshState>>({})
  const candidates = new Map<string, { flight: RefreshFlight; candidate: SnapshotCandidate }>(), requests = new Map<string, AbortController>()
  let disposed = false
  const set = (id: string, value: TableRefreshState) => { if (!disposed) states.value = { ...states.value, [id]: value } }
  async function refresh(id: string) {
    if (disposed || requests.has(id)) return
    const pending = candidates.get(id)
    let flight: RefreshFlight, candidate: SnapshotCandidate
    const abort = new AbortController(); requests.set(id, abort); set(id, { status: 'loading' })
    try {
      if (pending) { ({ flight, candidate } = pending); candidates.delete(id) }
      else {
        const started = beginRefresh(options.session.snapshot(), options.target(), id)
        if ('kind' in started) throw new Error(started.code === 'unresolved_binding' ? 'Choose a source before refreshing this table.' : 'The table source changed. Open its source details.')
        flight = started
        const request = flight
        candidate = await (options.gate ?? openGate)(() => (options.fetch ?? fetchTableSnapshot)(options.space, request.connectionId, { target: request.target, bindingId: request.bindingId,
          expectedConnectionRevision: request.connectionRevision, startingSnapshot: request.startingSnapshot }, abort.signal))
      }
      const scopeMatches = () => !disposed && requests.get(id) === abort && JSON.stringify(flight.target) === JSON.stringify(options.target())
      if (!scopeMatches()) return
      const result = await acceptRefresh(options.session, flight, candidate, pending ? 'explicit' : 'automatic', Date.now(), { canAccept: () => scopeMatches() && !options.composing(), selection: options.selection })
      if (!scopeMatches()) return
      if (result.kind === 'applied') { set(id, { status: 'idle' }); return }
      if (result.code === 'stale_document' || result.code === 'blocked') {
        candidates.set(id, { flight, candidate }); set(id, { status: 'error', message: 'Article changed during refresh. Retry to use the fetched data.' })
      } else set(id, { status: 'error', message: result.code === 'expired_candidate' ? 'Fetched data expired. Retry refresh.' : 'The table source changed. Retry refresh.' })
    } catch (error) { if (!disposed) set(id, { status: 'error', message: toErrorMessage(error) }) }
    finally { if (requests.get(id) === abort) requests.delete(id) }
  }
  return { states, refresh, dispose() { disposed = true; for (const request of requests.values()) request.abort(); requests.clear(); candidates.clear() } }
}