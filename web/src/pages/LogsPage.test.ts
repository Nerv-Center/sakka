import { config, mount, flushPromises, enableAutoUnmount } from '@vue/test-utils'
import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest'
import { createI18n } from 'vue-i18n'
import { createRouter, createMemoryHistory } from 'vue-router'
import { defineComponent } from 'vue'
import en from '@/i18n/locales/en.json'

config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]

vi.mock('@/api/client', () => ({
  listAudit: vi.fn(async () => [{ id: 1, user_id: 2, action: 'space.create', created_at: 1_700_000_100 }]),
  getConnectionLog: vi.fn(async () => ({ entries: [{ id: 9, ip: '203.0.113.5', reason: 'tor', score: 92, provider: 'sfs', country: 'DE', hits: 47, first_seen: '2026-07-19T09:12:00Z', last_seen: '2026-07-21T14:29:00Z' }], total: 1, page: 1, limit: 50 })),
  listHoneypot: vi.fn(async () => ({ entries: [{ ip: '185.220.101.44', user_agent: 'curl', hits: 12, first_seen: 1_700_000_000, last_seen: 1_700_000_050 }], total: 1 })),
  unblockHoneypot: vi.fn(async () => ({ removed: true })),
  listBaitaiJobs: vi.fn(async () => ({ encoder_online: true, jobs: [{ id: 7, media_filename: 'a.mp4', backend: 'b', kind: 'video', status: 'failed', progress: 0, attempts: 1, created_at: 1_700_000_200, completed_at: 1_700_000_260 }] })),
  moveBlockToAllow: vi.fn(async () => ({ id: 1, ip: '203.0.113.5', note: '', created_at: '' })),
}))

import LogsPage from './LogsPage.vue'
import * as client from '@/api/client'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import MultiSelect from '@/components/ui/MultiSelect.vue'
import OptionSelect from '@/components/ui/OptionSelect.vue'

// Fixture timestamps deliberately mix raw Unix-seconds (audit/honeypot/encode,
// ~Nov 2023) with an ISO date near "today" (firewall, 2026) so the
// newest-first assertion below is meaningful. We pin Date.now() just after
// the Nov-2023 cluster: the three old rows land inside the default 7-day
// window (real "now"), and the 2026 firewall row — being in the "future"
// relative to that pin — always satisfies `at >= cutoff` while still sorting
// as numerically largest (newest). This keeps the test deterministic instead
// of depending on the real wall clock, which would silently break this suite
// once real time drifts the firewall fixture itself outside a 7-day window.
const FIXED_NOW_MS = 1_700_000_300_000

enableAutoUnmount(afterEach)

const Stub = defineComponent({ template: '<div>stub</div>' })

function makeRouter() {
  return createRouter({
    history: createMemoryHistory(),
    routes: [
      { path: '/admin/logs', component: Stub },
      { path: '/admin/baitai', component: Stub },
    ],
  })
}

async function mountPage(path = '/admin/logs') {
  const router = makeRouter()
  router.push(path)
  await router.isReady()
  const wrapper = mount(LogsPage, { global: { plugins: [router] }, attachTo: document.body })
  await flushPromises()
  return { wrapper, router }
}

beforeEach(() => {
  vi.clearAllMocks()
  vi.spyOn(Date, 'now').mockReturnValue(FIXED_NOW_MS)
})

describe('LogsPage', () => {

  it('initializes search from a destination link and follows query navigation', async () => {
    const { wrapper, router } = await mountPage('/admin/logs?category=audit&search=absent')
    expect(wrapper.findAll('[data-row-key]')).toHaveLength(0)
    await router.push('/admin/logs?category=audit&search=space.create')
    await flushPromises()
    expect(wrapper.findAll('[data-row-key]')).toHaveLength(1)
    await router.push('/admin/logs?search=185.220')
    await flushPromises()
    expect(wrapper.get('[data-row-key]').text()).toContain('185.220.101.44')
  })

  it('keeps crawler observations searchable by their stable action after formatting', async () => {
    vi.mocked(client.listAudit).mockResolvedValueOnce([{
      id: 1, user_id: 2, action: 'crawler.observation', created_at: 1_700_000_100,
      detail: JSON.stringify({ reason: 'requests', scope: 'client',
        counts: { requests: 3, documents: 1, bytes: 100, concurrent: 1 },
        limits: { requests: 2, documents: 60, bytes: 20971520, concurrent: 8 },
        window_seconds: 600, identity: { status: 'not_search', provider: null },
        ip: '192.0.2.1', account_id: null,
      }),
    } as Awaited<ReturnType<typeof client.listAudit>>[number]])
    const { wrapper } = await mountPage('/admin/logs?category=audit&search=crawler.observation')
    expect(wrapper.findAll('[data-row-key]')).toHaveLength(1)
    expect(wrapper.get('[data-row-key]').text()).toContain('Threshold exceeded')
    expect(wrapper.get('[data-row-key]').text()).not.toContain('"reason"')
  })

  it('fetches all four sources and merges newest-first', async () => {
    const { wrapper } = await mountPage()
    expect(client.listAudit).toHaveBeenCalled()
    expect(client.getConnectionLog).toHaveBeenCalled()
    expect(client.listHoneypot).toHaveBeenCalled()
    expect(client.listBaitaiJobs).toHaveBeenCalled()
    const rows = wrapper.findAll('[data-row-key]')
    expect(rows.length).toBe(4)
    // firewall last_seen 2026-07-21 is newest
    expect(rows[0]!.text()).toContain('203.0.113.5')
  })

  it('move-to-allowlist action calls moveBlockToAllow with the row IP and drops the row', async () => {
    const { wrapper } = await mountPage()
    // rows: [firewall, encode, audit, honeypot] newest-first — firewall is rows[0]
    await wrapper.findAll('[data-row-key]')[0]!.trigger('click')
    await wrapper.find('[data-testid="log-action"]').trigger('click')
    await flushPromises()
    expect(client.moveBlockToAllow).toHaveBeenCalledWith('203.0.113.5')
    // Optimistic drop rather than a full refetch — the row is gone, no reload.
    expect(wrapper.findAll('[data-row-key]').length).toBe(3)
    expect(wrapper.findComponent(ErrorBanner).exists()).toBe(false)
  })

  it('move-to-allowlist failure shows the action error and retains the row', async () => {
    vi.mocked(client.moveBlockToAllow).mockRejectedValueOnce(new Error('nope'))
    const { wrapper } = await mountPage()
    // rows: [firewall, encode, audit, honeypot] newest-first — firewall is rows[0]
    await wrapper.findAll('[data-row-key]')[0]!.trigger('click')
    await wrapper.find('[data-testid="log-action"]').trigger('click')
    await flushPromises()
    expect(client.moveBlockToAllow).toHaveBeenCalledWith('203.0.113.5')
    // No optimistic drop on failure — the row must still be there.
    expect(wrapper.findAll('[data-row-key]').length).toBe(4)
    const banner = wrapper.find('[data-testid="logs-action-error"]')
    expect(banner.exists()).toBe(true)
    expect(banner.text()).toContain('nope')
  })

  it('link action navigates to the action target route', async () => {
    const { wrapper, router } = await mountPage()
    const rows = wrapper.findAll('[data-row-key]')
    // rows[1] is the encode job (newest-first: firewall, encode, audit, honeypot)
    await rows[1]!.trigger('click')
    await wrapper.find('[data-testid="log-action"]').trigger('click')
    await flushPromises()
    expect(router.currentRoute.value.path).toBe('/admin/baitai')
  })

  it('degrades gracefully when one source fails instead of blanking the page', async () => {
    vi.mocked(client.getConnectionLog).mockRejectedValueOnce(new Error('boom'))
    const { wrapper } = await mountPage()
    // audit + honeypot + encode still render; only firewall's contribution is missing.
    expect(wrapper.findAll('[data-row-key]').length).toBe(3)
    expect(wrapper.text()).not.toContain('203.0.113.5')
    expect(wrapper.findComponent(ErrorBanner).exists()).toBe(false)
  })

  it('initializes the category filter from the URL and preserves unrelated query state', async () => {
    const { wrapper, router } = await mountPage('/admin/logs?category=honeypot&from=settings')
    const rows = wrapper.findAll('[data-row-key]')
    expect(rows).toHaveLength(1)
    expect(rows[0]!.text()).toContain('185.220.101.44')

    await wrapper.get('[data-testid="logs-tab-all"]').trigger('click')
    await flushPromises()
    await wrapper.get('[data-testid="logs-tab-audit"]').trigger('click')
    await flushPromises()
    expect(router.currentRoute.value.query).toEqual({ category: 'audit', from: 'settings' })
  })

  it('uses the 30-day retention window for a direct honeypot destination', async () => {
    const twentyDaysAgo = Math.floor((FIXED_NOW_MS - 20 * 86_400_000) / 1000)
    vi.mocked(client.listHoneypot).mockResolvedValueOnce({
      entries: [{ ip: '185.220.101.44', user_agent: 'curl', hits: 12, first_seen: twentyDaysAgo - 60, last_seen: twentyDaysAgo }],
      total: 1,
    })

    const { wrapper } = await mountPage('/admin/logs?category=honeypot')
    expect(wrapper.findComponent(OptionSelect).props('modelValue')).toBe('30')
    expect(wrapper.get('[data-row-key]').text()).toContain('185.220.101.44')
  })

  it('uses compact responsive padding', async () => {
    const { wrapper } = await mountPage()
    expect(wrapper.get('[data-testid="logs-content"]').classes()).toEqual(expect.arrayContaining(['p-4', 'sm:p-8']))
  })

  it('shows a honeypot-only load error and retries without hiding other feeds', async () => {
    let resolveRetry!: (value: { entries: Array<{ ip: string; user_agent: string; hits: number; first_seen: number; last_seen: number }>; total: number }) => void
    vi.mocked(client.listHoneypot)
      .mockRejectedValueOnce(new Error('honeypot unavailable'))
      .mockReturnValueOnce(new Promise(resolve => { resolveRetry = resolve }))
    const { wrapper } = await mountPage()

    expect(wrapper.findAll('[data-row-key]')).toHaveLength(3)
    const loadError = wrapper.get('[data-testid="honeypot-load-error"]')
    expect(loadError.text()).toContain('Could not load honeypot activity. Reload the page to try again.')
    expect(loadError.text()).toContain('honeypot unavailable')

    await wrapper.get('[data-testid="honeypot-retry"]').trigger('click')
    expect(wrapper.get('[data-testid="honeypot-loading"]').text()).toContain('Loading honeypot activity')
    expect(wrapper.get('[data-testid="honeypot-retry"]').attributes('disabled')).toBeDefined()
    resolveRetry({ entries: [{ ip: '185.220.101.44', user_agent: 'curl', hits: 12, first_seen: 1_700_000_000, last_seen: 1_700_000_050 }], total: 1 })
    await flushPromises()
    expect(client.listHoneypot).toHaveBeenCalledTimes(2)
    expect(wrapper.find('[data-testid="honeypot-load-error"]').exists()).toBe(false)
    expect(wrapper.findAll('[data-row-key]')).toHaveLength(4)
  })

  it('unblocks a honeypot IP and refreshes only that source', async () => {
    vi.mocked(client.listHoneypot)
      .mockResolvedValueOnce({ entries: [{ ip: '185.220.101.44', user_agent: 'curl', hits: 12, first_seen: 1_700_000_000, last_seen: 1_700_000_050 }], total: 1 })
      .mockResolvedValueOnce({ entries: [], total: 0 })
    const { wrapper } = await mountPage('/admin/logs?category=honeypot')

    await wrapper.get('[data-row-key]').trigger('click')
    await wrapper.get('[data-testid="log-action"]').trigger('click')
    await flushPromises()

    expect(client.unblockHoneypot).toHaveBeenCalledWith('185.220.101.44')
    expect(client.listHoneypot).toHaveBeenCalledTimes(2)
    expect(client.listAudit).toHaveBeenCalledTimes(1)
    expect(client.getConnectionLog).toHaveBeenCalledTimes(1)
    expect(client.listBaitaiJobs).toHaveBeenCalledTimes(1)
    expect(wrapper.findAll('[data-row-key]')).toHaveLength(0)
    expect(wrapper.get('[data-testid="logs-tab-all"]').text()).toBe('All 3')
    expect(wrapper.get('[data-testid="logs-tab-audit"]').text()).toBe('Audit 1')
  })

  it('ignores a duplicate unblock while that IP is already pending', async () => {
    let resolveUnblock!: (value: { removed: boolean }) => void
    vi.mocked(client.unblockHoneypot).mockReturnValueOnce(new Promise(resolve => { resolveUnblock = resolve }))
    vi.mocked(client.listHoneypot)
      .mockResolvedValueOnce({ entries: [{ ip: '185.220.101.44', user_agent: 'curl', hits: 12, first_seen: 1_700_000_000, last_seen: 1_700_000_050 }], total: 1 })
      .mockResolvedValueOnce({ entries: [], total: 0 })
    const { wrapper } = await mountPage('/admin/logs?category=honeypot')
    await wrapper.get('[data-row-key]').trigger('click')

    const action = wrapper.get('[data-testid="log-action"]')
    await action.trigger('click')
    await action.trigger('click')
    expect(client.unblockHoneypot).toHaveBeenCalledTimes(1)
    expect(action.attributes('disabled')).toBeDefined()

    resolveUnblock({ removed: true })
    await flushPromises()
  })

  it('keeps the honeypot row and reports an unblock failure', async () => {
    vi.mocked(client.unblockHoneypot).mockRejectedValueOnce(new Error('unblock denied'))
    const { wrapper } = await mountPage('/admin/logs?category=honeypot')

    await wrapper.get('[data-row-key]').trigger('click')
    await wrapper.get('[data-testid="log-action"]').trigger('click')
    await flushPromises()

    expect(wrapper.findAll('[data-row-key]')).toHaveLength(1)
    expect(wrapper.get('[data-testid="logs-action-error"]').text()).toContain('unblock denied')
    expect(client.listHoneypot).toHaveBeenCalledTimes(1)
  })

  it('filters compose across severity and category with AND semantics', async () => {
    const { wrapper } = await mountPage()
    const multiSelects = wrapper.findAllComponents(MultiSelect)
    expect(multiSelects.length).toBe(1) // Severity only; categories use the tabs

    // severity=error matches firewall(tor) and encode(failed)
    await multiSelects[0]!.vm.$emit('update:modelValue', ['error'])
    expect(wrapper.findAll('[data-row-key]').length).toBe(2)

    // AND category=firewall narrows the same active severity filter to 1
    await wrapper.get('[data-testid="logs-tab-firewall"]').trigger('click')
    await flushPromises()
    const rows = wrapper.findAll('[data-row-key]')
    expect(rows.length).toBe(1)
    expect(rows[0]!.text()).toContain('203.0.113.5')
  })

  it('an empty multi-select filter means no filter on that dimension', async () => {
    const { wrapper } = await mountPage()
    const multiSelects = wrapper.findAllComponents(MultiSelect)
    await multiSelects[0]!.vm.$emit('update:modelValue', ['error'])
    expect(wrapper.findAll('[data-row-key]').length).toBe(2)
    await multiSelects[0]!.vm.$emit('update:modelValue', [])
    expect(wrapper.findAll('[data-row-key]').length).toBe(4)
  })

  it('search filters by actor or summary, case-insensitively', async () => {
    const { wrapper } = await mountPage()
    await wrapper.find('[data-testid="filter-search"]').setValue('TOR')
    const rows = wrapper.findAll('[data-row-key]')
    expect(rows.length).toBe(1)
    expect(rows[0]!.text()).toContain('203.0.113.5')
  })

  it('search finds an audit row by its event key behind the sentence', async () => {
    vi.mocked(client.listAudit).mockResolvedValueOnce([{
      id: 3, user_id: 2, username: 'teodor', action: 'invite.redeem', created_at: 1_700_000_100,
      resource_type: 'invitation', resource_id: '91bd6a6b16e947439f5b234e227db20557a6ca39d6d43f657d58cf9dc6ff8d9b',
      detail: JSON.stringify({ role: 'user', scope_type: 'site', scope_value: null }),
    } as Awaited<ReturnType<typeof client.listAudit>>[number]])
    const { wrapper } = await mountPage()
    await wrapper.find('[data-testid="filter-search"]').setValue('invite.redeem')
    const rows = wrapper.findAll('[data-row-key]')
    expect(rows).toHaveLength(1)
    expect(rows[0]!.text()).toContain('Accepted an invitation')
    expect(rows[0]!.text()).not.toContain('invite.redeem')
    expect(rows[0]!.text()).not.toContain('scope_type')
  })

  it('choosing Error in Severity lists the errors', async () => {
    const { wrapper } = await mountPage()
    await wrapper.getComponent(MultiSelect).vm.$emit('update:modelValue', ['error'])
    const rows = wrapper.findAll('[data-row-key]')
    // firewall (tor) and encode (failed) are the two errors
    expect(rows).toHaveLength(2)
    expect(rows.map(row => row.text()).join(' ')).toContain('203.0.113.5')
    expect(rows.map(row => row.text()).join(' ')).toContain('a.mp4')
  })

  it('puts severity, time window and search in the table toolbar', async () => {
    const { wrapper } = await mountPage()
    const toolbar = wrapper.get('.table-card')
    expect(toolbar.findComponent(MultiSelect).exists()).toBe(true)
    expect(toolbar.findComponent(OptionSelect).exists()).toBe(true)
    expect(toolbar.find('[data-testid="filter-search"]').exists()).toBe(true)
    expect(wrapper.text()).not.toContain('Filter')
  })
})

describe('Logs category tabs', () => {
  it('shows each category with its count and no error count', async () => {
    const { wrapper } = await mountPage()
    const tabs = wrapper.findAll('[role="tab"]')
    expect(tabs.map(tab => tab.text())).toEqual(['All 4', 'Audit 1', 'Firewall 1', 'Honeypot 1', 'Encode 1'])
    expect(wrapper.text()).not.toMatch(/\d+\s*errors?\b/)
    expect(wrapper.get('[data-testid="logs-tab-all"]').attributes('aria-selected')).toBe('true')
  })

  it('shows one category at a time and writes it to the address', async () => {
    const { wrapper, router } = await mountPage('/admin/logs?from=settings')
    await wrapper.get('[data-testid="logs-tab-audit"]').trigger('click')
    await flushPromises()
    expect(wrapper.findAll('[data-row-key]')).toHaveLength(1)
    expect(wrapper.get('[data-testid="logs-tab-audit"]').attributes('aria-selected')).toBe('true')
    expect(router.currentRoute.value.query).toEqual({ category: 'audit', from: 'settings' })

    await wrapper.get('[data-testid="logs-tab-firewall"]').trigger('click')
    await flushPromises()
    const rows = wrapper.findAll('[data-row-key]')
    expect(rows).toHaveLength(1)
    expect(rows[0]!.text()).toContain('203.0.113.5')
    expect(wrapper.get('[data-testid="logs-tab-audit"]').attributes('aria-selected')).toBe('false')
    expect(router.currentRoute.value.query).toEqual({ category: 'firewall', from: 'settings' })

    await wrapper.get('[data-testid="logs-tab-all"]').trigger('click')
    await flushPromises()
    expect(wrapper.findAll('[data-row-key]')).toHaveLength(4)
    expect(router.currentRoute.value.query).toEqual({ from: 'settings' })
  })

  it('opens the first category of an older link that named several', async () => {
    const { wrapper } = await mountPage('/admin/logs?category=bogus,firewall,audit')
    const rows = wrapper.findAll('[data-row-key]')
    expect(rows).toHaveLength(1)
    expect(rows[0]!.text()).toContain('203.0.113.5')
    expect(wrapper.get('[data-testid="logs-tab-firewall"]').attributes('aria-selected')).toBe('true')
  })
})
