/**
 * Data layer for the Rules tab — one unified, lazily-loaded, recency-sorted
 * list over the allow and block tables, windowed 200 rows at a time from
 * each of `listAllowlist`/`listBlocklist`. No Vue component
 * dependency: this composable owns fetching, merge-sorting, and the cache
 * mutations that back optimistic add/remove/flip, so it's testable without
 * mounting anything.
 *
 * `flipVerdict` is deliberately a bare exported function, not a method on
 * the composable — it only orchestrates the four existing mutation
 * endpoints and has no cache state of its own. The caller (RulesTab.vue)
 * is responsible for the optimistic mutate-before-await / revert-in-catch
 * dance around it, using `insertRule`/`removeRule` below, exactly like
 * DashboardTab.vue's toggleMaster does for the master switch. It resolves
 * with the server's own AllowEntry/BlocklistEntry (not void) so the caller
 * can replace its optimistic placeholder with the real id/createdAt —
 * without that, a row flipped more than once could eventually collide with
 * an unrelated row already in the target cache (see RulesTab.vue's onFlip).
 */
import { ref, computed, type ComputedRef, type Ref } from 'vue'
import {
  listAllowlist, listBlocklist,
  addAllowlist, addBlocklist,
  removeAllowlist, moveBlockToAllow,
} from '@/api/client'
import type { AllowEntry, BlocklistEntry } from '@/api/types'
import { toMillis } from '@/logs/logEntry'
import { toErrorMessage } from '@/utils/error'

export type RuleVerdict = 'allow' | 'block'
export type RuleFilter = 'all' | RuleVerdict

export interface FirewallRule {
  id: number
  ip: string
  note: string
  createdAt: string
  verdict: RuleVerdict
}

/** Rows fetched per window from each source endpoint. */
const WINDOW_SIZE = 200

interface SourceCache {
  items: FirewallRule[]
  /** Next offset to request from this source. */
  offset: number
  /** Server-reported total for this source; 0 until the first fetch resolves. */
  total: number
  /** Distinguishes "genuinely empty" (total 0, fetched) from "not fetched
   *  yet" (also total 0) so `exhausted` can't read true before any request
   *  has actually gone out. */
  fetchedOnce: boolean
}

function freshCache(): SourceCache {
  return { items: [], offset: 0, total: 0, fetchedOnce: false }
}

function allowEntryToRule(e: AllowEntry): FirewallRule {
  return { id: e.id, ip: e.ip, note: e.note, createdAt: e.created_at, verdict: 'allow' }
}

/** BlocklistEntry's note-field is spelled `reason` on the wire — normalized
 *  to `note` here so the rest of the tab never has to know the two tables
 *  name the same concept differently. */
function blockEntryToRule(e: BlocklistEntry): FirewallRule {
  return { id: e.id, ip: e.ip, note: e.reason, createdAt: e.created_at, verdict: 'block' }
}

/** Maps a server response entity to a FirewallRule for the given verdict.
 *  Shared by `addRule` (committing a freshly-created row) and by
 *  RulesTab.vue's onFlip (reconciling a successful flip's optimistic
 *  placeholder with the server's real id/createdAt). */
export function entryToRule(entry: AllowEntry | BlocklistEntry, verdict: RuleVerdict): FirewallRule {
  return verdict === 'allow' ? allowEntryToRule(entry as AllowEntry) : blockEntryToRule(entry as BlocklistEntry)
}

/**
 * Merge two createdAt-desc-sorted rule lists into one createdAt-desc list.
 * Both `listAllowlist`/`listBlocklist` return rows `ORDER BY created_at
 * DESC` (sakka-db firewall.rs), and this module only ever appends
 * newly-fetched pages to the end of a source's cache or unshifts a
 * just-created/just-flipped row at the front — both preserve that
 * invariant — so a linear two-pointer merge is correct and cheaper than
 * re-sorting the whole accumulated list on every read.
 */
function mergeDesc(a: FirewallRule[], b: FirewallRule[]): FirewallRule[] {
  const merged: FirewallRule[] = []
  let i = 0
  let j = 0
  while (i < a.length && j < b.length) {
    merged.push(toMillis(a[i]!.createdAt) >= toMillis(b[j]!.createdAt) ? a[i++]! : b[j++]!)
  }
  while (i < a.length) merged.push(a[i++]!)
  while (j < b.length) merged.push(b[j++]!)
  return merged
}

export interface UseFirewallRules {
  rules: ComputedRef<FirewallRule[]>
  totals: ComputedRef<{ allow: number; block: number }>
  loadedCount: ComputedRef<number>
  exhausted: ComputedRef<boolean>
  filter: Ref<RuleFilter>
  loading: Ref<boolean>
  error: Ref<string>
  loadMore: () => Promise<void>
  addRule: (ip: string, note: string, verdict: RuleVerdict) => Promise<void>
  insertRule: (rule: FirewallRule) => void
  removeRule: (id: number, verdict: RuleVerdict) => void
}

export function useFirewallRules(): UseFirewallRules {
  const allowCache = ref<SourceCache>(freshCache())
  const blockCache = ref<SourceCache>(freshCache())
  const filter = ref<RuleFilter>('all')
  const loading = ref(true)
  const error = ref('')
  let fetching = false

  const rules = computed<FirewallRule[]>(() => {
    if (filter.value === 'allow') return allowCache.value.items
    if (filter.value === 'block') return blockCache.value.items
    return mergeDesc(allowCache.value.items, blockCache.value.items)
  })

  const totals = computed(() => ({ allow: allowCache.value.total, block: blockCache.value.total }))
  const loadedCount = computed(() => rules.value.length)

  const exhausted = computed(() => {
    const allowDone = allowCache.value.items.length >= allowCache.value.total
    const blockDone = blockCache.value.items.length >= blockCache.value.total
    if (filter.value === 'allow') return allowDone
    if (filter.value === 'block') return blockDone
    return allowDone && blockDone
  })

  /** Fetches the next window for one source. No-ops once that source is
   *  known-exhausted, so a `loadMore()` call while filter='all' but only
   *  one side still has pages left costs exactly one request, not two. */
  async function fetchSource(kind: RuleVerdict): Promise<void> {
    const cacheRef = kind === 'allow' ? allowCache : blockCache
    const before = cacheRef.value
    if (before.fetchedOnce && before.items.length >= before.total) return

    const res = kind === 'allow'
      ? await listAllowlist(WINDOW_SIZE, before.offset)
      : await listBlocklist(WINDOW_SIZE, before.offset)

    const mapped: FirewallRule[] = kind === 'allow'
      ? res.entries.map(e => allowEntryToRule(e as AllowEntry))
      : res.entries.map(e => blockEntryToRule(e as BlocklistEntry))

    // Re-read after the await instead of writing from the `before` snapshot
    // above: an insertRule/removeRule (add-rule modal, verdict flip, row
    // remove) can land on this same cache while the request was in flight —
    // e.g. a scroll-triggered loadMore overlapping an add — and building the
    // write below from the stale snapshot would silently discard it, so the
    // row would flicker back / disappear until the next fetch. Only the
    // request param and the early-exit check above use `before`; everything
    // written below reads `current`.
    const current = cacheRef.value

    // A row inserted locally (add-rule / flip) between windows can otherwise
    // reappear once the next offset-based page happens to include it —
    // cheap id-based dedup keeps the visible list from ever showing the
    // same rule twice. (It does not fully solve offset-drift from a
    // concurrent insert shifting later pages by one; that's an accepted,
    // pre-existing limitation of the offset-paginated list/blocklist API,
    // not something introduced here.)
    const known = new Set(current.items.map(r => r.id))
    const appended = mapped.filter(r => !known.has(r.id))

    // insertRule/removeRule already applied their +1/-1 to `total`
    // optimistically; `res.total` only reflects the server as of when this
    // request was issued, so re-adding that local delta (`drift`) on top of
    // it keeps the header count matching what the user just did instead of
    // this fetch silently reverting it.
    const drift = current.total - before.total

    cacheRef.value = {
      items: [...current.items, ...appended],
      // Advances by what was actually fetched — a local insert/remove
      // doesn't shift the server-side window, so this stays keyed off
      // `before.offset`, not `current.offset`.
      offset: before.offset + res.entries.length,
      total: res.total + drift,
      fetchedOnce: true,
    }
  }

  /**
   * Loads the next window. The very first call loads window 0 of whichever
   * source(s) the current filter needs — there is no separate init/load
   * function; calling this once is how the initial fetch happens at all.
   */
  async function loadMore(): Promise<void> {
    if (fetching) return
    fetching = true
    error.value = ''
    try {
      const sources: RuleVerdict[] = filter.value === 'all' ? ['allow', 'block'] : [filter.value]
      await Promise.all(sources.map(fetchSource))
    } catch (e) {
      error.value = toErrorMessage(e, 'Could not load rules. Reload the page to try again.')
    } finally {
      fetching = false
      loading.value = false
    }
  }

  /** Local cache insert — no API call. Used both by `addRule` (after a
   *  successful create) and by the component around `flipVerdict`/remove
   *  for optimistic mutate-then-revert. Ignores an id already present so a
   *  revert can't double-insert. */
  function insertRule(rule: FirewallRule): void {
    const cacheRef = rule.verdict === 'allow' ? allowCache : blockCache
    if (cacheRef.value.items.some(r => r.id === rule.id)) return
    cacheRef.value = {
      ...cacheRef.value,
      items: [rule, ...cacheRef.value.items],
      total: cacheRef.value.total + 1,
    }
  }

  /** Local cache removal — no API call. Counterpart to `insertRule`. */
  function removeRule(id: number, verdict: RuleVerdict): void {
    const cacheRef = verdict === 'allow' ? allowCache : blockCache
    if (!cacheRef.value.items.some(r => r.id === id)) return
    cacheRef.value = {
      ...cacheRef.value,
      items: cacheRef.value.items.filter(r => r.id !== id),
      total: Math.max(0, cacheRef.value.total - 1),
    }
  }

  /** Commit-only (not optimistic): a new rule has no real id/createdAt
   *  until the server assigns them, so there's nothing honest to show
   *  before the request resolves. The caller (the add-rule modal) provides
   *  its own pending affordance instead of an optimistic row. */
  async function addRule(ip: string, note: string, verdict: RuleVerdict): Promise<void> {
    const entry = verdict === 'allow' ? await addAllowlist(ip, note) : await addBlocklist(ip, note)
    insertRule(entryToRule(entry, verdict))
  }

  return {
    rules, totals, loadedCount, exhausted, filter, loading, error,
    loadMore, addRule, insertRule, removeRule,
  }
}

/**
 * Thrown when an allow→block flip's `addBlocklist` call fails AND the
 * automatic revert (re-adding to the allowlist) ALSO fails. In that case
 * the rule is in neither table server-side — `removeAllowlist` already
 * succeeded, and neither `addBlocklist` nor the revert `addAllowlist` did.
 * Distinguished from an ordinary flip failure (where the revert succeeded
 * and the rule really is back where it started) so the caller never
 * pretends the rule was restored when it wasn't. Carries both underlying
 * errors — the revert's rejection would otherwise silently mask the
 * original one.
 */
export class RevertFailedError extends Error {
  constructor(public readonly originalError: unknown, public readonly revertError: unknown) {
    super(
      `${toErrorMessage(originalError, 'the action failed')} `
      + `(revert also failed: ${toErrorMessage(revertError, 'unknown error')})`,
    )
    this.name = 'RevertFailedError'
  }
}

/**
 * Flips a rule's verdict via the existing endpoints, resolving with the
 * server's own AllowEntry/BlocklistEntry so the caller can reconcile its
 * optimistic placeholder with real server truth. block→allow is a single
 * call (`moveBlockToAllow`); allow→block has no direct endpoint, so it's
 * composed as remove-then-add, with a revert (re-add to allowlist) if the
 * add-to-blocklist half fails — and if that revert ALSO fails, throws
 * `RevertFailedError` instead of the plain original error, since the rule
 * is now in neither table and the caller must not treat it as restored.
 */
export async function flipVerdict(rule: FirewallRule): Promise<AllowEntry | BlocklistEntry> {
  if (rule.verdict === 'block') {
    return await moveBlockToAllow(rule.ip)
  }
  await removeAllowlist(rule.ip)
  try {
    return await addBlocklist(rule.ip, rule.note)
  } catch (e) {
    try {
      await addAllowlist(rule.ip, rule.note)
    } catch (revertError) {
      throw new RevertFailedError(e, revertError)
    }
    throw e
  }
}
