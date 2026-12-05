import { config, mount, flushPromises } from '@vue/test-utils'
import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import type { AllowEntry, BlocklistEntry } from '@/api/types'
// Vite's `?raw` suffix: the SFC's own source, for the layout rules that only
// exist in its scoped style block (Happy DOM does no layout).
import rulesTabSource from './RulesTab.vue?raw'

config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]

vi.mock('@/api/client', () => ({
  listAllowlist: vi.fn(),
  listBlocklist: vi.fn(),
  addAllowlist: vi.fn(),
  addBlocklist: vi.fn(),
  removeAllowlist: vi.fn(),
  removeBlocklist: vi.fn(),
  moveBlockToAllow: vi.fn(),
}))

import RulesTab from './RulesTab.vue'
import * as client from '@/api/client'

function allowEntry(overrides: Partial<AllowEntry> = {}): AllowEntry {
  return { id: 1, ip: '192.168.1.0/24', note: 'Office network', created_at: '2026-07-20T10:00:00Z', ...overrides }
}
function blockEntry(overrides: Partial<BlocklistEntry> = {}): BlocklistEntry {
  return { id: 100, ip: '198.51.100.23', reason: 'Spam source', created_at: '2026-07-20T11:00:00Z', ...overrides }
}

/** Manually-triggerable IntersectionObserver stand-in — jsdom has no real
 *  layout engine, so the sentinel is exercised by invoking the stored
 *  callback directly rather than actually scrolling anything. */
class IntersectionObserverMock {
  static instances: IntersectionObserverMock[] = []
  callback: IntersectionObserverCallback
  observe = vi.fn()
  unobserve = vi.fn()
  disconnect = vi.fn()
  constructor(callback: IntersectionObserverCallback) {
    this.callback = callback
    IntersectionObserverMock.instances.push(this)
  }
  trigger(isIntersecting = true) {
    this.callback([{ isIntersecting } as IntersectionObserverEntry], this as unknown as IntersectionObserver)
  }
}
vi.stubGlobal('IntersectionObserver', IntersectionObserverMock)

let mountedWrappers: ReturnType<typeof mount>[] = []

// BaseModal uses <Teleport to="body">, so its content lands in document.body,
// not under the wrapper's own root — attachTo is required for that content
// to be part of the live document at all (see TemplatePickerModal.test.ts,
// which establishes this exact pattern), and `q()` queries it directly since
// wrapper.find() only walks the wrapper's own subtree.
async function mountTab() {
  const wrapper = mount(RulesTab, { attachTo: document.body })
  mountedWrappers.push(wrapper)
  await flushPromises()
  return wrapper
}

function q(sel: string): HTMLElement | null {
  return document.body.querySelector(sel)
}

function setInputValue(el: Element | null, value: string) {
  const input = el as HTMLInputElement
  input.value = value
  input.dispatchEvent(new Event('input'))
}

beforeEach(() => {
  vi.clearAllMocks()
  IntersectionObserverMock.instances = []
  vi.mocked(client.listAllowlist).mockResolvedValue({ entries: [], total: 0 })
  vi.mocked(client.listBlocklist).mockResolvedValue({ entries: [], total: 0 })
})

afterEach(() => {
  for (const wrapper of mountedWrappers) wrapper.unmount()
  mountedWrappers = []
})

describe('RulesTab — load failure', () => {
  it('shows no explanation footnote under the rules list', async () => {
  const wrapper = await mountTab()
  await flushPromises()
  expect(wrapper.text()).not.toContain('Allow always wins over Block.')
})

it('surfaces a failed initial load via fw-action-error instead of failing silently', async () => {
    vi.mocked(client.listAllowlist).mockRejectedValue(new Error('backend unreachable'))
    vi.mocked(client.listBlocklist).mockResolvedValue({ entries: [], total: 0 })

    const wrapper = await mountTab()

    expect(wrapper.find('[data-testid="fw-action-error"]').text()).toContain('backend unreachable')
  })
})

describe('RulesTab — rendering', () => {
  it('renders the group header total and one row per rule, most recent first', async () => {
    vi.mocked(client.listAllowlist).mockResolvedValue({ entries: [allowEntry()], total: 1 })
    vi.mocked(client.listBlocklist).mockResolvedValue({ entries: [blockEntry()], total: 1 })

    const wrapper = await mountTab()

    expect(wrapper.find('[data-testid="fw-rules-total"]').text()).toContain('2')
    const rows = wrapper.findAll('[data-testid="fw-rule-row"]')
    expect(rows).toHaveLength(2)
    // block's created_at (11:00) is newer than allow's (10:00).
    expect(rows[0]!.text()).toContain('198.51.100.23')
    expect(rows[0]!.text()).toContain('Spam source')
    expect(rows[0]!.find('[data-testid="fw-rule-verdict"]').text()).toContain('Block')
    expect(rows[1]!.text()).toContain('192.168.1.0/24')
    expect(rows[1]!.find('[data-testid="fw-rule-verdict"]').text()).toContain('Allow')
  })

  it('draws Add rule as the filled primary button with the add icon', async () => {
    const wrapper = await mountTab()
    const add = wrapper.find('[data-testid="fw-rule-add"]')
    expect(add.classes()).toContain('btn-primary')
    expect(add.classes()).not.toContain('btn-secondary')
    expect(add.find('.i-carbon-add').exists()).toBe(true)
    expect(add.text()).toBe('Add rule')
  })

  it('shows the EmptyState when there are zero rules', async () => {
    const wrapper = await mountTab()
    expect(wrapper.find('[data-testid="fw-rules-empty"]').exists()).toBe(true)
    expect(wrapper.find('[data-testid="fw-rule-row"]').exists()).toBe(false)
  })

  it('the remove control exists in the DOM unconditionally — not hover-gated by v-if — so touch users (no hover state) can reach it', async () => {
    vi.mocked(client.listBlocklist).mockResolvedValue({ entries: [blockEntry()], total: 1 })
    const wrapper = await mountTab()
    // No hover is simulated anywhere in this test (jsdom doesn't evaluate
    // real :hover/@media(hover) anyway) — the control's presence here proves
    // it's always rendered and only CSS-opacity-gated for the mouse case, so
    // a touch user, who has no hover state, can still reach it.
    const removeBtn = wrapper.find('[data-testid="fw-rule-remove"]')
    expect(removeBtn.exists()).toBe(true)
    expect(removeBtn.attributes('disabled')).toBeUndefined()
  })
})

describe('RulesTab — narrow screens', () => {
  it('wraps the toolbar instead of squeezing the search to its icon and cutting off the verdict filter', () => {
    expect(rulesTabSource).toMatch(/\.rules-head\s*\{[^}]*flex-wrap:\s*wrap/)
    // A zero flex basis let the search shrink to nothing before the row
    // would wrap; a real basis makes it take a row of its own instead.
    expect(rulesTabSource).toMatch(/\.rules-search\s*\{[^}]*flex:\s*1 1 \d+(\.\d+)?rem/)
  })

  it('keeps a rule\'s verdict and remove buttons together, moving them under an address that needs the room', async () => {
    vi.mocked(client.listBlocklist).mockResolvedValue({
      entries: [blockEntry({ ip: '2001:0db8:85a3:0000:0000:8a2e:0370:7334' })], total: 1,
    })
    const wrapper = await mountTab()
    const row = wrapper.get('[data-testid="fw-rule-row"]')
    const actions = row.get('.rule-actions')
    expect(actions.find('[data-testid="fw-rule-verdict"]').exists()).toBe(true)
    expect(actions.find('[data-testid="fw-rule-remove"]').exists()).toBe(true)
    expect(rulesTabSource).toMatch(/\.rule-row\s*\{[^}]*flex-wrap:\s*wrap/)
    expect(rulesTabSource).toMatch(/\.rule-actions\s*\{[^}]*margin-left:\s*auto/)
    // A full IPv6 address has no break opportunity of its own.
    expect(rulesTabSource).toMatch(/\.r-main\s*\{[^}]*overflow-wrap:\s*anywhere/)
  })
})

describe('RulesTab — search (client-side, over loaded rows)', () => {
  it('the search input has an aria-label, since its placeholder alone is not an accessible name', async () => {
    const wrapper = await mountTab()
    const input = wrapper.find('[data-testid="fw-rule-search"]')
    expect(input.attributes('aria-label')).toBeTruthy()
    expect(input.attributes('aria-label')).toBe('Search rules')
  })

  it('narrows to rows whose ip or note match, and re-widens when cleared', async () => {
    vi.mocked(client.listAllowlist).mockResolvedValue({ entries: [allowEntry({ id: 1, ip: '10.0.0.1', note: 'quiet office' })], total: 1 })
    vi.mocked(client.listBlocklist).mockResolvedValue({ entries: [blockEntry({ id: 2, ip: '10.0.0.2', reason: 'loud spammer' })], total: 1 })

    const wrapper = await mountTab()
    expect(wrapper.findAll('[data-testid="fw-rule-row"]')).toHaveLength(2)

    await wrapper.find('[data-testid="fw-rule-search"]').setValue('spammer')
    let rows = wrapper.findAll('[data-testid="fw-rule-row"]')
    expect(rows).toHaveLength(1)
    expect(rows[0]!.text()).toContain('10.0.0.2')

    await wrapper.find('[data-testid="fw-rule-search"]').setValue('10.0.0')
    rows = wrapper.findAll('[data-testid="fw-rule-row"]')
    expect(rows).toHaveLength(2)

    await wrapper.find('[data-testid="fw-rule-search"]').setValue('nothing-matches-this')
    expect(wrapper.find('[data-testid="fw-rules-empty"]').exists()).toBe(true)
  })
})

describe('RulesTab — verdict filter', () => {
  it('All | Allow | Block switches which source(s) render', async () => {
    vi.mocked(client.listAllowlist).mockResolvedValue({ entries: [allowEntry()], total: 1 })
    vi.mocked(client.listBlocklist).mockResolvedValue({ entries: [blockEntry()], total: 1 })

    const wrapper = await mountTab()
    expect(wrapper.findAll('[data-testid="fw-rule-row"]')).toHaveLength(2)

    const filterButtons = wrapper.find('[data-testid="fw-rule-filter"]').findAll('button')
    const allowBtn = filterButtons.find(b => b.text() === 'Allow')!
    const blockBtn = filterButtons.find(b => b.text() === 'Block')!
    const allBtn = filterButtons.find(b => b.text() === 'All')!

    await allowBtn.trigger('click')
    let rows = wrapper.findAll('[data-testid="fw-rule-row"]')
    expect(rows).toHaveLength(1)
    expect(rows[0]!.text()).toContain('192.168.1.0/24')

    await blockBtn.trigger('click')
    rows = wrapper.findAll('[data-testid="fw-rule-row"]')
    expect(rows).toHaveLength(1)
    expect(rows[0]!.text()).toContain('198.51.100.23')

    await allBtn.trigger('click')
    expect(wrapper.findAll('[data-testid="fw-rule-row"]')).toHaveLength(2)
  })
})

describe('RulesTab — verdict flip', () => {
  it('block row: clicking the verdict pill calls only moveBlockToAllow and flips the pill to Allow', async () => {
    vi.mocked(client.listBlocklist).mockResolvedValue({ entries: [blockEntry({ ip: '9.9.9.9' })], total: 1 })
    vi.mocked(client.moveBlockToAllow).mockResolvedValue(allowEntry({ ip: '9.9.9.9' }))

    const wrapper = await mountTab()
    await wrapper.find('[data-testid="fw-rule-verdict"]').trigger('click')
    await flushPromises()

    expect(client.moveBlockToAllow).toHaveBeenCalledWith('9.9.9.9')
    expect(client.removeAllowlist).not.toHaveBeenCalled()
    expect(wrapper.find('[data-testid="fw-rule-verdict"]').text()).toContain('Allow')
  })

  it('flipping a row whose id coincidentally collides with an unrelated row already in the target list does not drop it', async () => {
    // allow and block are independently-autoincrementing tables — id 42
    // legitimately existing in both, for two unrelated rows, is expected.
    vi.mocked(client.listAllowlist).mockResolvedValue({ entries: [allowEntry({ id: 42, ip: '1.1.1.1', note: 'unrelated allow row' })], total: 1 })
    vi.mocked(client.listBlocklist).mockResolvedValue({ entries: [blockEntry({ id: 42, ip: '2.2.2.2', reason: 'flip me' })], total: 1 })
    vi.mocked(client.moveBlockToAllow).mockResolvedValue(allowEntry({ id: 999, ip: '2.2.2.2', note: 'flip me' }))

    const wrapper = await mountTab()
    const blockRow = wrapper.findAll('[data-testid="fw-rule-row"]').find(r => r.text().includes('2.2.2.2'))!
    await blockRow.find('[data-testid="fw-rule-verdict"]').trigger('click')
    await flushPromises()

    // Both the unrelated pre-existing allow row AND the just-flipped one
    // must still be visible.
    const rows = wrapper.findAll('[data-testid="fw-rule-row"]')
    expect(rows.some(r => r.text().includes('1.1.1.1'))).toBe(true)
    expect(rows.some(r => r.text().includes('2.2.2.2'))).toBe(true)
    expect(rows).toHaveLength(2)
  })

  it('allow row: clicking the verdict pill calls removeAllowlist then addBlocklist and flips the pill to Block', async () => {
    vi.mocked(client.listAllowlist).mockResolvedValue({ entries: [allowEntry({ ip: '8.8.8.8', note: 'watch this one' })], total: 1 })
    vi.mocked(client.removeAllowlist).mockResolvedValue({ removed: true })
    vi.mocked(client.addBlocklist).mockResolvedValue(blockEntry({ ip: '8.8.8.8', reason: 'watch this one' }))

    const wrapper = await mountTab()
    await wrapper.find('[data-testid="fw-rule-verdict"]').trigger('click')
    await flushPromises()

    expect(client.removeAllowlist).toHaveBeenCalledWith('8.8.8.8')
    expect(client.addBlocklist).toHaveBeenCalledWith('8.8.8.8', 'watch this one')
    expect(wrapper.find('[data-testid="fw-rule-verdict"]').text()).toContain('Block')
  })

  it('flips optimistically before the API resolves, and reverts + shows fw-action-error when the add-to-blocklist half fails', async () => {
    vi.mocked(client.listAllowlist).mockResolvedValue({ entries: [allowEntry({ ip: '7.7.7.7', note: 'probe' })], total: 1 })
    vi.mocked(client.removeAllowlist).mockResolvedValue({ removed: true })

    // Deferred (not pre-settled) so the assertion right after the click can
    // only pass if the pill genuinely flipped before this promise resolved —
    // same reasoning as DashboardTab.test.ts's toggle-switch tests.
    let rejectAdd!: (e: Error) => void
    vi.mocked(client.addBlocklist).mockReturnValue(new Promise((_resolve, reject) => { rejectAdd = reject }))
    vi.mocked(client.addAllowlist).mockResolvedValue(allowEntry({ ip: '7.7.7.7', note: 'probe' }))

    const wrapper = await mountTab()
    await wrapper.find('[data-testid="fw-rule-verdict"]').trigger('click')

    // Optimistic: already shows Block while addBlocklist is still pending.
    expect(wrapper.find('[data-testid="fw-rule-verdict"]').text()).toContain('Block')

    rejectAdd(new Error('duplicate ip'))
    await flushPromises()

    // Reverted + the revert call fired.
    expect(wrapper.find('[data-testid="fw-rule-verdict"]').text()).toContain('Allow')
    expect(client.addAllowlist).toHaveBeenCalledWith('7.7.7.7', 'probe')
    expect(wrapper.find('[data-testid="fw-action-error"]').text()).toContain('duplicate ip')
  })

  it('reconciles a successful flip with the server-assigned entry, so a later flip-back cannot collide with an id the table reused meanwhile', async () => {
    // 2.2.2.2 starts in block with id 42. It gets flipped to allow (server
    // assigns a fresh, unrelated id, 500), then a NEW block rule is added
    // that the server happens to assign id 42 — the id 2.2.2.2 itself just
    // vacated. If the cache still carried 2.2.2.2's OPTIMISTIC placeholder
    // (-42) instead of having reconciled to 500, flipping 2.2.2.2 back to
    // block would compute -(-42) = 42 for its own optimistic step, which
    // now collides with the just-added row — and insertRule's dedupe-by-id
    // would silently drop 2.2.2.2 instead of showing it.
    vi.mocked(client.listAllowlist).mockResolvedValue({ entries: [], total: 0 })
    vi.mocked(client.listBlocklist).mockResolvedValue({ entries: [blockEntry({ id: 42, ip: '2.2.2.2', reason: 'flip me' })], total: 1 })
    vi.mocked(client.moveBlockToAllow).mockResolvedValue(allowEntry({ id: 500, ip: '2.2.2.2', note: 'flip me' }))
    vi.mocked(client.removeAllowlist).mockResolvedValue({ removed: true })
    vi.mocked(client.addBlocklist)
      .mockResolvedValueOnce(blockEntry({ id: 42, ip: 'other-new-row', reason: 'added meanwhile' }))
      .mockResolvedValueOnce(blockEntry({ id: 99, ip: '2.2.2.2', reason: 'flip me' }))

    const wrapper = await mountTab()

    // Flip 2.2.2.2 to allow (reconciles to real id 500).
    await wrapper.find('[data-testid="fw-rule-verdict"]').trigger('click')
    await flushPromises()

    // Add a new block rule; the server reuses id 42.
    await wrapper.find('[data-testid="fw-rule-add"]').trigger('click')
    setInputValue(q('[data-testid="fw-rule-modal-ip"]'), 'other-new-row')
    await flushPromises()
    q('[data-testid="fw-rule-modal-commit"]')!.click()
    await flushPromises()

    // Flip 2.2.2.2 straight back to block.
    const target = wrapper.findAll('[data-testid="fw-rule-row"]').find(r => r.text().includes('2.2.2.2'))!
    await target.find('[data-testid="fw-rule-verdict"]').trigger('click')
    await flushPromises()

    const rows = wrapper.findAll('[data-testid="fw-rule-row"]')
    expect(rows.some(r => r.text().includes('other-new-row'))).toBe(true)
    expect(rows.some(r => r.text().includes('2.2.2.2'))).toBe(true)
    expect(rows).toHaveLength(2)
  })

  it('when the revert ALSO fails, removes the row entirely instead of lying that it was restored, and shows a distinct message', async () => {
    vi.mocked(client.listAllowlist).mockResolvedValue({ entries: [allowEntry({ ip: '9.1.1.1', note: 'x' })], total: 1 })
    vi.mocked(client.removeAllowlist).mockResolvedValue({ removed: true })
    vi.mocked(client.addBlocklist).mockRejectedValue(new Error('duplicate ip'))
    vi.mocked(client.addAllowlist).mockRejectedValue(new Error('network down'))

    const wrapper = await mountTab()
    await wrapper.find('[data-testid="fw-rule-verdict"]').trigger('click')
    await flushPromises()

    // Not shown as Allow (its old verdict) and not shown as Block — the row
    // is genuinely gone from both lists, matching server reality (removeAllowlist
    // succeeded; neither addBlocklist nor the addAllowlist revert did).
    expect(wrapper.find('[data-testid="fw-rule-row"]').exists()).toBe(false)
    expect(wrapper.find('[data-testid="fw-rules-empty"]').exists()).toBe(true)

    const banner = wrapper.find('[data-testid="fw-action-error"]')
    expect(banner.text()).toContain('9.1.1.1')
    // Distinct from the ordinary single-failure message — this one states
    // the rule needs to be re-added, not just that the update failed.
    expect(banner.text()).not.toBe('Failed to update the rule')
  })
})

describe('RulesTab — remove', () => {
  it('removes optimistically before the API resolves, and reverts + shows fw-action-error on failure', async () => {
    vi.mocked(client.listBlocklist).mockResolvedValue({ entries: [blockEntry({ ip: '6.6.6.6' })], total: 1 })

    let rejectRemove!: (e: Error) => void
    vi.mocked(client.removeBlocklist).mockReturnValue(new Promise((_resolve, reject) => { rejectRemove = reject }))

    const wrapper = await mountTab()
    await wrapper.find('[data-testid="fw-rule-remove"]').trigger('click')

    // Optimistic: row already gone while the DELETE is still pending.
    expect(wrapper.find('[data-testid="fw-rule-row"]').exists()).toBe(false)

    rejectRemove(new Error('network down'))
    await flushPromises()

    expect(wrapper.find('[data-testid="fw-rule-row"]').exists()).toBe(true)
    expect(wrapper.find('[data-testid="fw-action-error"]').text()).toContain('network down')
  })

  it('commits removal on success, calling removeAllowlist/removeBlocklist per the row\'s own verdict', async () => {
    vi.mocked(client.listAllowlist).mockResolvedValue({ entries: [allowEntry({ ip: '5.5.5.5' })], total: 1 })
    vi.mocked(client.removeAllowlist).mockResolvedValue({ removed: true })

    const wrapper = await mountTab()
    await wrapper.find('[data-testid="fw-rule-remove"]').trigger('click')
    await flushPromises()

    expect(client.removeAllowlist).toHaveBeenCalledWith('5.5.5.5')
    expect(wrapper.find('[data-testid="fw-rule-row"]').exists()).toBe(false)
  })
})

describe('RulesTab — add rule', () => {
  it('the ip and note inputs have aria-labels, since their placeholders alone are not accessible names', async () => {
    const wrapper = await mountTab()
    await wrapper.find('[data-testid="fw-rule-add"]').trigger('click')

    expect(q('[data-testid="fw-rule-modal-ip"]')?.getAttribute('aria-label')).toBe('IP address or CIDR')
    expect(q('[data-testid="fw-rule-modal-note"]')?.getAttribute('aria-label')).toBe('Note')
  })

  it('opens the modal, commits a single create call, unshifts the new row, and closes', async () => {
    vi.mocked(client.addBlocklist).mockResolvedValue(blockEntry({ id: 999, ip: '4.4.4.4', reason: 'new threat', created_at: '2026-08-01T00:00:00Z' }))

    const wrapper = await mountTab()
    await wrapper.find('[data-testid="fw-rule-add"]').trigger('click')

    setInputValue(q('[data-testid="fw-rule-modal-ip"]'), '4.4.4.4')
    setInputValue(q('[data-testid="fw-rule-modal-note"]'), 'new threat')
    // Default verdict is Block; leave it as-is.
    await flushPromises()

    q('[data-testid="fw-rule-modal-commit"]')!.click()
    await flushPromises()

    expect(client.addBlocklist).toHaveBeenCalledWith('4.4.4.4', 'new threat')
    expect(client.addAllowlist).not.toHaveBeenCalled()
    expect(q('[data-testid="fw-rule-modal-commit"]')).toBeNull() // modal closed
    const rows = wrapper.findAll('[data-testid="fw-rule-row"]')
    expect(rows).toHaveLength(1)
    expect(rows[0]!.text()).toContain('4.4.4.4')
  })

  it('keeps the modal open and shows fw-action-error inside it when the create call fails', async () => {
    vi.mocked(client.addBlocklist).mockRejectedValue(new Error('ip already listed'))

    const wrapper = await mountTab()
    await wrapper.find('[data-testid="fw-rule-add"]').trigger('click')

    setInputValue(q('[data-testid="fw-rule-modal-ip"]'), '3.3.3.3')
    await flushPromises()
    q('[data-testid="fw-rule-modal-commit"]')!.click()
    await flushPromises()

    expect(q('[data-testid="fw-rule-modal-commit"]')).not.toBeNull() // still open
    // Its own dedicated testid — never fw-action-error, so the two error
    // banners (page-level row actions vs. in-modal add) can't collide.
    expect(q('[data-testid="fw-rule-modal-error"]')?.textContent).toContain('ip already listed')
    expect(q('[data-testid="fw-action-error"]')).toBeNull()
  })

  it('disables commit until an ip is entered', async () => {
    const wrapper = await mountTab()
    await wrapper.find('[data-testid="fw-rule-add"]').trigger('click')

    expect(q('[data-testid="fw-rule-modal-commit"]')!.hasAttribute('disabled')).toBe(true)
    setInputValue(q('[data-testid="fw-rule-modal-ip"]'), '1.2.3.4')
    await flushPromises()
    expect(q('[data-testid="fw-rule-modal-commit"]')!.hasAttribute('disabled')).toBe(false)
  })
})

describe('RulesTab — lazy loading', () => {
  it('shows "N of M loaded" while unexhausted and hides it once the sentinel-triggered loadMore reaches the total', async () => {
    vi.mocked(client.listAllowlist)
      .mockResolvedValueOnce({ entries: [allowEntry({ id: 1 })], total: 2 })
      .mockResolvedValueOnce({ entries: [allowEntry({ id: 2 })], total: 2 })

    const wrapper = await mountTab()
    const loadedLine = wrapper.find('[data-testid="fw-rules-loaded"]')
    expect(loadedLine.exists()).toBe(true)
    expect(loadedLine.text()).toContain('1')
    expect(loadedLine.text()).toContain('2')

    expect(IntersectionObserverMock.instances.length).toBeGreaterThan(0)
    IntersectionObserverMock.instances.at(-1)!.trigger(true)
    await flushPromises()

    expect(client.listAllowlist).toHaveBeenCalledTimes(2)
    expect(client.listAllowlist).toHaveBeenLastCalledWith(200, 1)
    expect(wrapper.findAll('[data-testid="fw-rule-row"]')).toHaveLength(2)
    expect(wrapper.find('[data-testid="fw-rules-loaded"]').exists()).toBe(false)
  })

  it('disconnects the observer on unmount', async () => {
    vi.mocked(client.listAllowlist).mockResolvedValue({ entries: [allowEntry()], total: 5 })
    const wrapper = await mountTab()
    const instance = IntersectionObserverMock.instances.at(-1)!
    wrapper.unmount()
    mountedWrappers = mountedWrappers.filter(w => w !== wrapper)
    expect(instance.disconnect).toHaveBeenCalled()
  })
})

describe('RulesTab — "/" focuses search', () => {
  it('pressing / with nothing editable focused focuses the search input', async () => {
    const wrapper = await mountTab()
    const input = wrapper.find('[data-testid="fw-rule-search"]').element as HTMLInputElement
    expect(document.activeElement).not.toBe(input)

    const event = new KeyboardEvent('keydown', { key: '/', bubbles: true, cancelable: true })
    document.dispatchEvent(event)

    expect(document.activeElement).toBe(input)
    expect(event.defaultPrevented).toBe(true)
  })

  it('typing / while already focused in the search input is not hijacked', async () => {
    const wrapper = await mountTab()
    const input = wrapper.find('[data-testid="fw-rule-search"]').element as HTMLInputElement
    input.focus()

    const event = new KeyboardEvent('keydown', { key: '/', bubbles: true, cancelable: true })
    input.dispatchEvent(event)

    expect(event.defaultPrevented).toBe(false)
  })

  it('removes the document keydown listener on unmount', async () => {
    const addSpy = vi.spyOn(document, 'addEventListener')
    const wrapper = await mountTab()
    const registered = addSpy.mock.calls.find(([type]) => type === 'keydown')
    expect(registered).toBeDefined()
    const handler = registered![1]

    const removeSpy = vi.spyOn(document, 'removeEventListener')
    wrapper.unmount()
    mountedWrappers = mountedWrappers.filter(w => w !== wrapper)

    expect(removeSpy).toHaveBeenCalledWith('keydown', handler)
    addSpy.mockRestore()
    removeSpy.mockRestore()
  })
})

describe('RulesTab — add dialog usability', () => {
  it('starts in the address field and keeps page shortcuts out of the dialog', async () => {
    const w = await mountTab()
    await w.get('[data-testid="fw-rule-add"]').trigger('click')
    await flushPromises()
    expect(document.activeElement).toBe(q('[data-testid="fw-rule-modal-ip"]'))
    const cancel = q('[data-testid="fw-rule-modal-cancel"]')!
    cancel.focus()
    cancel.dispatchEvent(new KeyboardEvent('keydown', { key: '/', bubbles: true }))
    expect(document.activeElement).toBe(cancel)
  })

  it('submits the Allow choice using a semantic form', async () => {
    vi.mocked(client.addAllowlist).mockResolvedValue(allowEntry({ ip: '2001:db8::/32' }))
    const w = await mountTab()
    await w.get('[data-testid="fw-rule-add"]').trigger('click')
    setInputValue(q('[data-testid="fw-rule-modal-ip"]'), ' 2001:db8::/32 ')
    q('input[name="firewall-rule-verdict"][value="allow"]')!.click()
    await flushPromises()
    expect(q('[data-testid="fw-rule-modal-commit"]')?.textContent).toContain('Add allow rule')
    q('[data-testid="fw-rule-modal-form"]')!.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true }))
    await flushPromises()
    expect(client.addAllowlist).toHaveBeenCalledWith('2001:db8::/32', '')
    expect(client.addBlocklist).not.toHaveBeenCalled()
  })

  it('locks the draft during submission and focuses an announced error while preserving it', async () => {
    let reject!: (error: Error) => void
    vi.mocked(client.addBlocklist).mockReturnValue(new Promise((_resolve, rej) => { reject = rej }))
    const w = await mountTab()
    await w.get('[data-testid="fw-rule-add"]').trigger('click')
    setInputValue(q('[data-testid="fw-rule-modal-ip"]'), '203.0.113.7')
    setInputValue(q('[data-testid="fw-rule-modal-note"]'), 'Repeated scraping')
    await flushPromises()
    q('[data-testid="fw-rule-modal-commit"]')!.click()
    await flushPromises()
    expect(q('[data-testid="fw-rule-modal-ip"]')!.matches(':disabled')).toBe(true)
    expect(q('input[name="firewall-rule-verdict"]')!.closest('fieldset')!.disabled).toBe(true)
    q('[data-testid="fw-rule-modal-form"]')!.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true }))
    expect(client.addBlocklist).toHaveBeenCalledTimes(1)
    reject(new Error('ip already listed'))
    await flushPromises()
    const error = q('[data-testid="fw-rule-modal-error"]')!
    expect(error.getAttribute('role')).toBe('alert')
    expect(document.activeElement).toBe(error)
    expect((q('[data-testid="fw-rule-modal-ip"]') as HTMLInputElement).value).toBe('203.0.113.7')
    expect((q('[data-testid="fw-rule-modal-note"]') as HTMLInputElement).value).toBe('Repeated scraping')
    expect(q('[data-testid="fw-rule-modal-ip"]')!.matches(':disabled')).toBe(false)
  })
})
