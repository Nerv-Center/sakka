import { describe, it, expect, vi, beforeEach } from 'vitest'

vi.mock('@/api/client', () => ({
  listAllowlist: vi.fn(),
  listBlocklist: vi.fn(),
  addAllowlist: vi.fn(),
  addBlocklist: vi.fn(),
  removeAllowlist: vi.fn(),
  moveBlockToAllow: vi.fn(),
}))

import { useFirewallRules, flipVerdict, entryToRule, RevertFailedError, type FirewallRule } from './useFirewallRules'
import * as client from '@/api/client'
import type { AllowEntry, BlocklistEntry } from '@/api/types'

function allowEntry(overrides: Partial<AllowEntry> = {}): AllowEntry {
  return { id: 1, ip: '198.51.100.1', note: 'allow note', created_at: '2026-07-20T10:00:00Z', ...overrides }
}

function blockEntry(overrides: Partial<BlocklistEntry> = {}): BlocklistEntry {
  return { id: 100, ip: '203.0.113.1', reason: 'block reason', created_at: '2026-07-20T10:00:00Z', ...overrides }
}

function rule(overrides: Partial<FirewallRule> = {}): FirewallRule {
  return { id: 1, ip: '198.51.100.1', note: 'x', createdAt: '2026-07-20T10:00:00Z', verdict: 'allow', ...overrides }
}

beforeEach(() => {
  vi.clearAllMocks()
})

describe('useFirewallRules — merge-sort', () => {
  it('interleaves allow and block rows by createdAt desc across both sources', async () => {
    vi.mocked(client.listAllowlist).mockResolvedValue({
      entries: [
        allowEntry({ id: 1, ip: '1.1.1.1', created_at: '2026-07-20T12:00:00Z' }),
        allowEntry({ id: 2, ip: '1.1.1.2', created_at: '2026-07-20T09:00:00Z' }),
      ],
      total: 2,
    })
    vi.mocked(client.listBlocklist).mockResolvedValue({
      entries: [
        blockEntry({ id: 10, ip: '2.2.2.1', created_at: '2026-07-20T11:00:00Z' }),
        blockEntry({ id: 11, ip: '2.2.2.2', created_at: '2026-07-20T08:00:00Z' }),
      ],
      total: 2,
    })

    const { rules, loadMore } = useFirewallRules()
    await loadMore()

    // 12:00 (allow 1) > 11:00 (block 10) > 09:00 (allow 2) > 08:00 (block 11)
    expect(rules.value.map(r => `${r.verdict}:${r.id}`)).toEqual(['allow:1', 'block:10', 'allow:2', 'block:11'])
  })
})

describe('useFirewallRules — loadMore / exhausted', () => {
  it('appends the next window per call and exhausted flips once loadedCount >= total; skips an already-exhausted source', async () => {
    vi.mocked(client.listAllowlist)
      .mockResolvedValueOnce({ entries: [allowEntry({ id: 1 })], total: 2 })
      .mockResolvedValueOnce({ entries: [allowEntry({ id: 2 })], total: 2 })
    // Block has nothing at all — exhausted from its very first fetch.
    vi.mocked(client.listBlocklist).mockResolvedValue({ entries: [], total: 0 })

    const { loadedCount, exhausted, loadMore } = useFirewallRules()

    await loadMore()
    expect(loadedCount.value).toBe(1)
    expect(exhausted.value).toBe(false)
    expect(client.listAllowlist).toHaveBeenCalledWith(200, 0)
    expect(client.listBlocklist).toHaveBeenCalledTimes(1)

    await loadMore()
    expect(loadedCount.value).toBe(2)
    expect(exhausted.value).toBe(true)
    expect(client.listAllowlist).toHaveBeenCalledWith(200, 1)
    // Block was already exhausted after call 1 — the second loadMore() must
    // not re-request it.
    expect(client.listBlocklist).toHaveBeenCalledTimes(1)
  })

  it('a locally-inserted rule does not get duplicated when a later window happens to include it again', async () => {
    vi.mocked(client.listAllowlist)
      .mockResolvedValueOnce({ entries: [allowEntry({ id: 1 }), allowEntry({ id: 2 })], total: 4 })
      // Second page overlaps id 2 (offset drift from a concurrent insert) and
      // adds one genuinely new row, id 3.
      .mockResolvedValueOnce({ entries: [allowEntry({ id: 2 }), allowEntry({ id: 3 })], total: 4 })
    vi.mocked(client.listBlocklist).mockResolvedValue({ entries: [], total: 0 })

    const { rules, loadMore } = useFirewallRules()
    await loadMore()
    await loadMore()

    const ids = rules.value.filter(r => r.verdict === 'allow').map(r => r.id).sort()
    expect(ids).toEqual([1, 2, 3])
  })
})

describe('useFirewallRules — fetchSource race with a concurrent local mutation', () => {
  it('an insertRule that lands while a loadMore() is in flight survives the write, and totals reflect it', async () => {
    // Page 1 settles normally, leaving the allow source unexhausted (1 of 2
    // loaded) so a second loadMore() actually issues a request instead of
    // no-oping.
    vi.mocked(client.listAllowlist).mockResolvedValueOnce({ entries: [allowEntry({ id: 1 })], total: 2 })
    vi.mocked(client.listBlocklist).mockResolvedValue({ entries: [], total: 0 })

    const { rules, totals, loadMore, insertRule } = useFirewallRules()
    await loadMore()
    expect(totals.value.allow).toBe(2)

    // Page 2 is deferred so a local mutation can land while it's in flight.
    let resolvePage2!: (v: { entries: AllowEntry[]; total: number }) => void
    vi.mocked(client.listAllowlist).mockReturnValueOnce(new Promise((resolve) => { resolvePage2 = resolve }))

    const inFlight = loadMore()
    // Simulates the add-rule modal committing (or a verdict flip) while the
    // scroll-triggered page-2 request above is still pending.
    insertRule(rule({ id: 5, ip: '9.9.9.9', note: 'inserted mid-flight', verdict: 'allow' }))
    expect(totals.value.allow).toBe(3) // insertRule's own optimistic bump

    resolvePage2({ entries: [allowEntry({ id: 2 })], total: 2 })
    await inFlight

    const ids = rules.value.filter(r => r.verdict === 'allow').map(r => r.id).sort((a, b) => a - b)
    // id 5 (inserted mid-flight) must still be present, not clobbered by the
    // page-2 write; id 2 is the newly-fetched row.
    expect(ids).toEqual([1, 2, 5])
    // res.total (2) + drift (current.total 3 - before.total 2 = 1) = 3.
    expect(totals.value.allow).toBe(3)
  })

  it('a removeRule that lands while a loadMore() is in flight stays removed, and totals reflect it', async () => {
    vi.mocked(client.listAllowlist).mockResolvedValueOnce({ entries: [allowEntry({ id: 1 })], total: 2 })
    vi.mocked(client.listBlocklist).mockResolvedValue({ entries: [], total: 0 })

    const { rules, totals, loadMore, removeRule } = useFirewallRules()
    await loadMore()
    expect(totals.value.allow).toBe(2)

    let resolvePage2!: (v: { entries: AllowEntry[]; total: number }) => void
    vi.mocked(client.listAllowlist).mockReturnValueOnce(new Promise((resolve) => { resolvePage2 = resolve }))

    const inFlight = loadMore()
    // Simulates removing id 1 (row-remove action) while page 2 is in flight.
    removeRule(1, 'allow')
    expect(totals.value.allow).toBe(1) // removeRule's own optimistic decrement

    // Server's page 2 still reports id 1's old total (2) — it hasn't caught
    // up with the removal yet — and, realistically, would not re-serve id 1
    // on a later page anyway; id 2 is a genuinely new row.
    resolvePage2({ entries: [allowEntry({ id: 2 })], total: 2 })
    await inFlight

    const ids = rules.value.filter(r => r.verdict === 'allow').map(r => r.id).sort((a, b) => a - b)
    // id 1 must stay gone — a stale-snapshot write would resurrect it here.
    expect(ids).toEqual([2])
    // res.total (2) + drift (current.total 1 - before.total 2 = -1) = 1.
    expect(totals.value.allow).toBe(1)
  })
})

describe('useFirewallRules — verdict filter', () => {
  it('narrows to one source without issuing extra fetches', async () => {
    vi.mocked(client.listAllowlist).mockResolvedValue({ entries: [allowEntry({ id: 1 })], total: 1 })
    vi.mocked(client.listBlocklist).mockResolvedValue({ entries: [blockEntry({ id: 10 })], total: 1 })

    const { rules, filter, loadMore } = useFirewallRules()
    await loadMore()
    expect(rules.value).toHaveLength(2)

    filter.value = 'allow'
    expect(rules.value).toHaveLength(1)
    expect(rules.value[0]!.verdict).toBe('allow')

    filter.value = 'block'
    expect(rules.value).toHaveLength(1)
    expect(rules.value[0]!.verdict).toBe('block')

    // Switching filter must be a pure view narrowing over what's already
    // cached — no network calls beyond the initial loadMore().
    expect(client.listAllowlist).toHaveBeenCalledTimes(1)
    expect(client.listBlocklist).toHaveBeenCalledTimes(1)
  })
})

describe('useFirewallRules — addRule', () => {
  it('commits via the right endpoint and unshifts the created entry, updating totals', async () => {
    vi.mocked(client.listAllowlist).mockResolvedValue({ entries: [], total: 0 })
    vi.mocked(client.listBlocklist).mockResolvedValue({ entries: [], total: 0 })
    vi.mocked(client.addBlocklist).mockResolvedValue(blockEntry({ id: 99, ip: '9.9.9.9', reason: 'spam wave', created_at: '2026-07-21T00:00:00Z' }))

    const { rules, totals, loadMore, addRule } = useFirewallRules()
    await loadMore()

    await addRule('9.9.9.9', 'spam wave', 'block')

    expect(client.addBlocklist).toHaveBeenCalledWith('9.9.9.9', 'spam wave')
    expect(totals.value.block).toBe(1)
    expect(rules.value[0]).toMatchObject({ id: 99, ip: '9.9.9.9', note: 'spam wave', verdict: 'block' })
  })
})

describe('useFirewallRules — insertRule / removeRule (local cache primitives)', () => {
  it('round-trips: insert adds + bumps total, remove deletes + drops total, without calling the API', () => {
    const { rules, totals, insertRule, removeRule } = useFirewallRules()
    const r = rule({ id: 5, verdict: 'allow' })

    insertRule(r)
    expect(rules.value).toContainEqual(r)
    expect(totals.value.allow).toBe(1)

    removeRule(5, 'allow')
    expect(rules.value).not.toContainEqual(r)
    expect(totals.value.allow).toBe(0)

    expect(client.listAllowlist).not.toHaveBeenCalled()
    expect(client.listBlocklist).not.toHaveBeenCalled()
  })

  it('total never goes negative when removing past zero', () => {
    const { totals, removeRule } = useFirewallRules()
    removeRule(999, 'block')
    expect(totals.value.block).toBe(0)
  })
})

describe('flipVerdict', () => {
  it('block -> allow calls only moveBlockToAllow, and resolves with its AllowEntry', async () => {
    const resolved = allowEntry({ id: 42, ip: '5.5.5.5' })
    vi.mocked(client.moveBlockToAllow).mockResolvedValue(resolved)

    const result = await flipVerdict(rule({ ip: '5.5.5.5', note: 'n', verdict: 'block' }))

    expect(client.moveBlockToAllow).toHaveBeenCalledWith('5.5.5.5')
    expect(client.removeAllowlist).not.toHaveBeenCalled()
    expect(client.addBlocklist).not.toHaveBeenCalled()
    // The caller (RulesTab.vue) reconciles its optimistic placeholder with
    // this — it must be the server's own entity, not discarded.
    expect(result).toBe(resolved)
  })

  it('allow -> block calls removeAllowlist then addBlocklist, in order, on success, and resolves with the BlocklistEntry', async () => {
    const calls: string[] = []
    let resolved!: BlocklistEntry
    vi.mocked(client.removeAllowlist).mockImplementation(async (ip: string) => { calls.push('remove:' + ip); return { removed: true } })
    vi.mocked(client.addBlocklist).mockImplementation(async (ip: string, note: string) => {
      calls.push('add:' + ip + ':' + note)
      resolved = blockEntry({ ip })
      return resolved
    })

    const result = await flipVerdict(rule({ ip: '6.6.6.6', note: 'spam', verdict: 'allow' }))

    expect(calls).toEqual(['remove:6.6.6.6', 'add:6.6.6.6:spam'])
    expect(client.addAllowlist).not.toHaveBeenCalled()
    expect(result).toBe(resolved)
  })

  it('allow -> block reverts (re-adds to allowlist) when addBlocklist rejects, and rethrows the original error', async () => {
    vi.mocked(client.removeAllowlist).mockResolvedValue({ removed: true })
    vi.mocked(client.addBlocklist).mockRejectedValue(new Error('duplicate ip'))
    vi.mocked(client.addAllowlist).mockResolvedValue(allowEntry())

    const target = rule({ ip: '7.7.7.7', note: 'probe', verdict: 'allow' })
    await expect(flipVerdict(target)).rejects.toThrow('duplicate ip')

    expect(client.removeAllowlist).toHaveBeenCalledWith('7.7.7.7')
    expect(client.addBlocklist).toHaveBeenCalledWith('7.7.7.7', 'probe')
    expect(client.addAllowlist).toHaveBeenCalledWith('7.7.7.7', 'probe')
  })

  it('allow -> block: when the revert ALSO fails, throws RevertFailedError carrying both failures instead of silently pretending the revert worked', async () => {
    vi.mocked(client.removeAllowlist).mockResolvedValue({ removed: true })
    vi.mocked(client.addBlocklist).mockRejectedValue(new Error('duplicate ip'))
    vi.mocked(client.addAllowlist).mockRejectedValue(new Error('network down'))

    const target = rule({ ip: '8.8.4.4', note: 'x', verdict: 'allow' })
    const caught: unknown = await flipVerdict(target).catch((e: unknown) => e)

    expect(caught).toBeInstanceOf(RevertFailedError)
    const err = caught as RevertFailedError
    expect(err.originalError).toBeInstanceOf(Error)
    expect((err.originalError as Error).message).toBe('duplicate ip')
    expect(err.revertError).toBeInstanceOf(Error)
    expect((err.revertError as Error).message).toBe('network down')
    // Neither underlying message is swallowed — both are still discoverable
    // from the thrown error itself (message string + properties).
    expect(err.message).toContain('duplicate ip')
    expect(err.message).toContain('network down')
  })
})

describe('entryToRule', () => {
  it('maps an AllowEntry with verdict allow', () => {
    expect(entryToRule(allowEntry({ id: 7, ip: '1.2.3.4', note: 'x', created_at: 't' }), 'allow'))
      .toEqual({ id: 7, ip: '1.2.3.4', note: 'x', createdAt: 't', verdict: 'allow' })
  })

  it('maps a BlocklistEntry with verdict block, normalizing reason -> note', () => {
    expect(entryToRule(blockEntry({ id: 8, ip: '5.6.7.8', reason: 'y', created_at: 't2' }), 'block'))
      .toEqual({ id: 8, ip: '5.6.7.8', note: 'y', createdAt: 't2', verdict: 'block' })
  })
})
