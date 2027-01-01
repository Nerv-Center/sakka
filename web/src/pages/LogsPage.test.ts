import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { createI18n } from 'vue-i18n'
import { createMemoryHistory, createRouter } from 'vue-router'
import { listLogs, type LogRow, type LogsResponse } from '@/api/logs'
import { moveBlockToAllow, unblockHoneypot } from '@/api/client'
import MultiSelect from '@/components/ui/MultiSelect.vue'
import OptionSelect from '@/components/ui/OptionSelect.vue'
import en from '@/i18n/locales/en.json'
import LogsPage from './LogsPage.vue'

vi.mock('@/api/logs', () => ({ listLogs: vi.fn() }))
vi.mock('@/api/client', () => ({
  listBaitaiJobs: vi.fn(async () => ({ jobs: [] })),
  moveBlockToAllow: vi.fn(async () => ({ id: 1, ip: '203.0.113.5', note: '', created_at: '' })),
  unblockHoneypot: vi.fn(async () => ({ removed: true })),
}))

const request = vi.mocked(listLogs)
const first = { days: 7, order: 'desc' } as const
const next = { ...first, list: 'L1', cursor: 'C1' }
const NEXT = 'button[aria-label="Next page"]'
const PREVIOUS = 'button[aria-label="Previous page"]'
const SEARCH = '[data-testid="filter-search"]'

function rows(count: number, from = 1): LogRow[] {
  return Array.from({ length: count }, (_, index) => {
    const id = from + index
    return { category: 'audit', severity: 'info', at: 1_700_000_000_000 - id, audit: { id, action: 'user.login', created_at: 1_700_000_000 } }
  })
}

function response(overrides: Partial<LogsResponse> = {}): LogsResponse {
  return {
    list: 'L1', entries: rows(50), next_cursor: 'C1', total: 120,
    totals: { audit: 2914, firewall: 0, honeypot: 118, encode: 19 }, failed: [], encode_newest_only: false,
    ...overrides,
  }
}

function pageTwo(overrides: Partial<LogsResponse> = {}): LogsResponse {
  return response({ entries: rows(50, 51), next_cursor: 'C2', total: null, totals: null, ...overrides })
}

async function render(path = '/admin/logs') {
  const component = { template: '<div />' }
  const router = createRouter({ history: createMemoryHistory(), routes: [
    { path: '/admin/logs', component },
    { path: '/admin/baitai', component },
  ] })
  await router.push(path)
  const wrapper = mount(LogsPage, {
    global: { plugins: [router, createI18n({ legacy: false, locale: 'en', messages: { en } })] },
  })
  await flushPromises()
  return { wrapper, router }
}

function pendingResponse() {
  let resolve!: (value: LogsResponse) => void
  const promise = new Promise<LogsResponse>(done => { resolve = done })
  return { promise, resolve }
}

function fakeSearchTimers() {
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
}

beforeEach(() => {
  vi.clearAllMocks()
  request.mockReset().mockResolvedValue(response())
})
enableAutoUnmount(afterEach)
afterEach(() => vi.useRealTimers())

describe('Logs server pages', () => {
  it('opens with one request that asks for totals and groups header and tab counts', async () => {
    const { wrapper } = await render()
    expect(request).toHaveBeenCalledTimes(1)
    expect(request).toHaveBeenCalledWith({ ...first, totals: true }, expect.any(AbortSignal))
    expect(wrapper.text()).toContain('3,051 log entries')
    expect(wrapper.get('[data-testid="logs-tab-audit"]').text()).toBe('Audit 2,914')
    expect(wrapper.get('[data-testid="logs-tab-firewall"]').text()).toBe('Firewall 0')
  })

  it('does not show a header count before totals arrive', async () => {
    const opening = pendingResponse()
    request.mockReturnValueOnce(opening.promise)
    const { wrapper } = await render()
    expect(wrapper.text()).toContain('Loading logs...')
    expect(wrapper.text()).not.toContain('0 log entries')
    opening.resolve(response())
    await flushPromises()
    expect(wrapper.text()).toContain('3,051 log entries')
  })

  it('Next sends the shown list and cursor and Previous uses the kept page', async () => {
    request.mockResolvedValueOnce(response()).mockResolvedValueOnce(pageTwo())
    const { wrapper } = await render()
    await wrapper.get(NEXT).trigger('click')
    await flushPromises()
    expect(request).toHaveBeenLastCalledWith(next, expect.any(AbortSignal))
    expect(wrapper.text()).toContain('51–100 of 120 log entries')
    expect(wrapper.get('[data-row-key]').attributes('data-row-key')).toBe('audit:51')
    await wrapper.get(PREVIOUS).trigger('click')
    expect(wrapper.get('[data-row-key]').attributes('data-row-key')).toBe('audit:1')
    await wrapper.get(NEXT).trigger('click')
    expect(wrapper.get('[data-row-key]').attributes('data-row-key')).toBe('audit:51')
    expect(request).toHaveBeenCalledTimes(2)
  })

  it.each(['severity', 'time window', 'category', 'search', 'order'])(
    'changing %s on a later page opens an uncounted list on page 1',
    async filter => {
      fakeSearchTimers()
      request.mockResolvedValueOnce(response()).mockResolvedValueOnce(pageTwo()).mockResolvedValue(response({ list: 'L2', totals: null }))
      const { wrapper } = await render()
      await wrapper.get(NEXT).trigger('click')
      await flushPromises()
      const expected = { ...first }
      switch (filter) {
        case 'severity':
          wrapper.getComponent(MultiSelect).vm.$emit('update:modelValue', ['error'])
          Object.assign(expected, { severities: ['error'] })
          break
        case 'time window':
          wrapper.getComponent(OptionSelect).vm.$emit('update:modelValue', '90')
          Object.assign(expected, { days: 90 })
          break
        case 'category':
          await wrapper.get('[data-testid="logs-tab-audit"]').trigger('click')
          Object.assign(expected, { category: 'audit' })
          break
        case 'search':
          await wrapper.get(SEARCH).setValue('lookup')
          await vi.advanceTimersByTimeAsync(300)
          Object.assign(expected, { q: 'lookup' })
          break
        case 'order':
          await wrapper.get('thead button').trigger('click')
          Object.assign(expected, { order: 'asc' })
          break
      }
      await flushPromises()
      expect(request).toHaveBeenCalledTimes(3)
      expect(request).toHaveBeenLastCalledWith(expected, expect.any(AbortSignal))
      expect(wrapper.text()).toContain('Page 1 of 3')
      expect(wrapper.text()).toContain('3,051 log entries')
    },
  )

  it('search waits 300 ms after the last keystroke', async () => {
    fakeSearchTimers()
    const { wrapper } = await render()
    await wrapper.get(SEARCH).setValue('a')
    await vi.advanceTimersByTimeAsync(100)
    await wrapper.get(SEARCH).setValue('ab')
    await vi.advanceTimersByTimeAsync(299)
    expect(request).toHaveBeenCalledTimes(1)
    await vi.advanceTimersByTimeAsync(1)
    expect(request).toHaveBeenCalledTimes(2)
    expect(request).toHaveBeenLastCalledWith({ ...first, q: 'ab' }, expect.any(AbortSignal))
  })

  it('a newer request aborts the older one and ignores its late answer', async () => {
    const older = pendingResponse()
    request.mockResolvedValueOnce(response()).mockReturnValueOnce(older.promise)
      .mockResolvedValueOnce(response({ entries: rows(1, 200), total: 1, totals: null }))
    const { wrapper } = await render()
    await wrapper.get(NEXT).trigger('click')
    const olderSignal = request.mock.calls[1]?.[1]
    await wrapper.get('[data-testid="logs-tab-audit"]').trigger('click')
    await flushPromises()
    expect(olderSignal?.aborted).toBe(true)
    older.resolve(pageTwo())
    await flushPromises()
    expect(wrapper.get('[data-row-key]').attributes('data-row-key')).toBe('audit:200')
  })

  it('ignores repeated Next clicks and shows the busy label after 300 ms', async () => {
    fakeSearchTimers()
    request.mockResolvedValueOnce(response()).mockReturnValueOnce(pendingResponse().promise)
    const { wrapper } = await render()
    await wrapper.get(NEXT).trigger('click')
    await wrapper.get(NEXT).trigger('click')
    expect(request).toHaveBeenCalledTimes(2)
    await vi.advanceTimersByTimeAsync(299)
    expect(wrapper.text()).toContain('Page 1 of 3')
    await vi.advanceTimersByTimeAsync(1)
    expect(wrapper.text()).toContain('Loading page 2')
    expect(wrapper.find('.list-pagination .animate-spin').exists()).toBe(true)
    expect(wrapper.get<HTMLButtonElement>(NEXT).element.disabled).toBe(true)
    expect(wrapper.get<HTMLButtonElement>(PREVIOUS).element.disabled).toBe(true)
  })

  it('keeps the shown rows after a failed page and retries its original request', async () => {
    request.mockResolvedValueOnce(response()).mockRejectedValueOnce(new Error('Server returned 503 Service Unavailable.'))
      .mockResolvedValueOnce(pageTwo())
    const { wrapper } = await render()
    await wrapper.get(NEXT).trigger('click')
    await flushPromises()
    expect(wrapper.get('[data-testid="logs-page-error"]').text())
      .toContain('Could not load page 2. Server returned 503 Service Unavailable.')
    expect(wrapper.get('[data-row-key]').attributes('data-row-key')).toBe('audit:1')
    await wrapper.get('[data-testid="logs-page-retry"]').trigger('click')
    await flushPromises()
    expect(request).toHaveBeenLastCalledWith(next, expect.any(AbortSignal))
    expect(wrapper.get('[data-row-key]').attributes('data-row-key')).toBe('audit:51')
    expect(wrapper.find('[data-testid="logs-page-error"]').exists()).toBe(false)
  })

  it.each([10, 0])('ends the list after a later page with %i rows', async count => {
    request.mockResolvedValueOnce(response())
      .mockResolvedValueOnce(pageTwo({ entries: rows(count, 51), next_cursor: null }))
    const { wrapper } = await render()
    await wrapper.get(NEXT).trigger('click')
    await flushPromises()
    expect(wrapper.get('[data-row-key]').attributes('data-row-key')).toBe(count ? 'audit:51' : 'audit:1')
    if (count) {
      expect(wrapper.text()).toContain('51–60 of 60 log entries')
      expect(wrapper.text()).toContain('Page 2 of 2')
      expect(wrapper.get<HTMLButtonElement>(NEXT).element.disabled).toBe(true)
    } else {
      expect(wrapper.find(NEXT).exists()).toBe(false)
    }
  })

  it.each([[5, 'No log entries match the filters.'], [0, 'No log entries yet.']])(
    'shows the right empty state when the total stored is %i',
    async (audit, message) => {
      request.mockResolvedValueOnce(response({ entries: [], total: 0, totals: { audit }, next_cursor: null }))
      const { wrapper } = await render()
      expect(wrapper.get('[data-testid="log-empty"]').text()).toBe(message)
    },
  )

  it('keeps the filter controls and waits for the response before showing a filtered empty state', async () => {
    const filtered = pendingResponse()
    request.mockResolvedValueOnce(response()).mockReturnValueOnce(filtered.promise)
    const { wrapper } = await render()
    await wrapper.get('[data-testid="logs-tab-audit"]').trigger('click')
    await flushPromises()
    expect(wrapper.find(SEARCH).exists()).toBe(true)
    expect(wrapper.findComponent(MultiSelect).exists()).toBe(true)
    expect(wrapper.text()).toContain('Loading logs...')
    expect(wrapper.find('[data-testid="log-empty"]').exists()).toBe(false)
    filtered.resolve(response({ entries: [], totals: null, total: 0, next_cursor: null }))
    await flushPromises()
    expect(wrapper.get('[data-testid="log-empty"]').text()).toBe('No log entries match the filters.')
  })

  it('keeps the filters visible after a failed filtered request without showing an empty result', async () => {
    request.mockResolvedValueOnce(response()).mockRejectedValueOnce(new Error('Server returned 503 Service Unavailable.'))
    const { wrapper } = await render()
    await wrapper.get('[data-testid="logs-tab-honeypot"]').trigger('click')
    await flushPromises()
    expect(wrapper.find(SEARCH).exists()).toBe(true)
    expect(wrapper.get('[data-testid="logs-page-error"]').text()).toContain('Could not load page 1.')
    expect(wrapper.find('[data-testid="log-empty"]').exists()).toBe(false)
  })

  it('names a failed source and keeps it when going back, then Retry opens with totals', async () => {
    request.mockResolvedValueOnce(response()).mockResolvedValueOnce(pageTwo({
      failed: [{ category: 'firewall', error: 'Something went wrong on the server.' }],
    })).mockResolvedValueOnce(response())
    const { wrapper } = await render()
    await wrapper.get(NEXT).trigger('click')
    await flushPromises()
    await wrapper.get(PREVIOUS).trigger('click')
    expect(wrapper.get('[data-testid="logs-source-failed-firewall"]').text())
      .toContain('Could not load firewall entries. Something went wrong on the server.')
    await wrapper.get('[data-testid="logs-source-retry-firewall"]').trigger('click')
    await flushPromises()
    expect(request).toHaveBeenLastCalledWith({ ...first, totals: true }, expect.any(AbortSignal))
    expect(wrapper.find('[data-testid="logs-source-failed-firewall"]').exists()).toBe(false)
  })

  it('shows the hub note on the All and Encode tabs', async () => {
    request.mockResolvedValue(response({ encode_newest_only: true }))
    const { wrapper } = await render()
    const note = '[data-testid="logs-encode-newest-only"]'
    expect(wrapper.get(note).text()).toBe('Only the 100 newest encoding jobs are listed.')
    await wrapper.get('[data-testid="logs-tab-encode"]').trigger('click')
    await flushPromises()
    expect(wrapper.find(note).exists()).toBe(true)
    await wrapper.get('[data-testid="logs-tab-audit"]').trigger('click')
    await flushPromises()
    expect(wrapper.find(note).exists()).toBe(false)
  })

  it('removes a moved firewall row without reloading the page', async () => {
    request.mockResolvedValueOnce(response({ entries: [{
      category: 'firewall', severity: 'error', at: 1_700_000_000_000,
      firewall: { id: 9, ip: '203.0.113.5', reason: 'tor', provider: 'tor', hits: 1, first_seen: '', last_seen: '' },
    }] }))
    const { wrapper } = await render()
    await wrapper.get('[data-row-key="firewall:9"]').trigger('click')
    await wrapper.get('[data-testid="log-action"]').trigger('click')
    await flushPromises()
    expect(moveBlockToAllow).toHaveBeenCalledWith('203.0.113.5')
    expect(wrapper.find('[data-row-key="firewall:9"]').exists()).toBe(false)
    expect(request).toHaveBeenCalledTimes(1)
  })

  it('reloads the shown page after unblocking and discards pages after it', async () => {
    const ip = '198.51.100.4'
    const honeypot: LogRow = { category: 'honeypot', severity: 'warning', at: 1_700_000_000_000, honeypot: { ip, user_agent: 'test', hits: 1, first_seen: 1, last_seen: 1 } }
    request.mockResolvedValueOnce(response()).mockResolvedValueOnce(pageTwo({ entries: [honeypot, ...rows(49, 51)] }))
      .mockResolvedValueOnce(pageTwo({ entries: rows(20, 101), next_cursor: null }))
      .mockResolvedValueOnce(response({ total: 119, totals: { audit: 2914, firewall: 0, honeypot: 117, encode: 19 } }))
      .mockResolvedValueOnce(pageTwo({ entries: rows(50, 51), list: 'L2', next_cursor: 'C3' }))
      .mockResolvedValueOnce(pageTwo({ entries: rows(19, 102), list: 'L2', next_cursor: null }))
    const { wrapper } = await render()
    await wrapper.get(NEXT).trigger('click')
    await flushPromises()
    await wrapper.get(NEXT).trigger('click')
    await flushPromises()
    await wrapper.get(PREVIOUS).trigger('click')
    await wrapper.get('[data-row-key="honeypot:' + ip + '"]').trigger('click')
    await wrapper.get('[data-testid="log-action"]').trigger('click')
    await flushPromises()
    expect(unblockHoneypot).toHaveBeenCalledWith(ip)
    expect(request).toHaveBeenNthCalledWith(4, { ...first, list: 'L1', totals: true }, expect.any(AbortSignal))
    expect(request).toHaveBeenLastCalledWith(next, expect.any(AbortSignal))
    expect(wrapper.text()).toContain('3,050 log entries')
    expect(wrapper.get('[data-testid="logs-tab-honeypot"]').text()).toBe('Honeypot 117')
    expect(wrapper.text()).toContain('51–100 of 119 log entries')
    expect(wrapper.find('[data-row-key="honeypot:' + ip + '"]').exists()).toBe(false)
    await wrapper.get(NEXT).trigger('click')
    await flushPromises()
    expect(request).toHaveBeenLastCalledWith({ ...first, list: 'L2', cursor: 'C3' }, expect.any(AbortSignal))
  })

  it('reloads the page that was unblocked if Next finishes during the action', async () => {
    const ip = '198.51.100.4'
    const honeypot: LogRow = { category: 'honeypot', severity: 'warning', at: 1, honeypot: { ip, user_agent: 'test', hits: 1, first_seen: 1, last_seen: 1 } }
    let finishUnblock!: (result: { removed: boolean }) => void
    vi.mocked(unblockHoneypot).mockReturnValueOnce(new Promise(resolve => { finishUnblock = resolve }))
    request.mockResolvedValueOnce(response()).mockResolvedValueOnce(pageTwo({ entries: [honeypot, ...rows(49, 51)] }))
      .mockResolvedValueOnce(pageTwo({ entries: rows(20, 101), next_cursor: null }))
      .mockResolvedValueOnce(response())
      .mockResolvedValueOnce(pageTwo())
    const { wrapper } = await render()
    await wrapper.get(NEXT).trigger('click')
    await flushPromises()
    await wrapper.get('[data-row-key="honeypot:' + ip + '"]').trigger('click')
    await wrapper.get('[data-testid="log-action"]').trigger('click')
    await wrapper.get(NEXT).trigger('click')
    await flushPromises()
    expect(wrapper.text()).toContain('Page 3 of 3')
    finishUnblock({ removed: true })
    await flushPromises()
    expect(request).toHaveBeenLastCalledWith(next, expect.any(AbortSignal))
    expect(wrapper.text()).toContain('Page 2 of 3')
    expect(wrapper.find('[data-row-key="honeypot:' + ip + '"]').exists()).toBe(false)
  })

  it('reloads page 1 with its list token and new counts after unblocking', async () => {
    const ip = '198.51.100.4'
    const honeypot: LogRow = { category: 'honeypot', severity: 'warning', at: 1, honeypot: { ip, user_agent: 'test', hits: 1, first_seen: 1, last_seen: 1 } }
    request.mockResolvedValueOnce(response({ entries: [honeypot], total: 1, next_cursor: null }))
      .mockResolvedValueOnce(response({ entries: [], total: 0, totals: { audit: 2914, firewall: 0, honeypot: 117, encode: 19 }, next_cursor: null }))
    const { wrapper } = await render()
    await wrapper.get('[data-row-key="honeypot:' + ip + '"]').trigger('click')
    await wrapper.get('[data-testid="log-action"]').trigger('click')
    await flushPromises()
    expect(request).toHaveBeenLastCalledWith({ ...first, list: 'L1', totals: true }, expect.any(AbortSignal))
    expect(wrapper.text()).toContain('3,050 log entries')
    expect(wrapper.get('[data-testid="logs-tab-honeypot"]').text()).toBe('Honeypot 117')
    expect(wrapper.find('[data-row-key="honeypot:' + ip + '"]').exists()).toBe(false)
  })

  it.each(['has loaded', 'is still loading'])(
    'asks for counts once the address is unblocked when the list of another tab %s',
    async list => {
      const ip = '198.51.100.4'
      const honeypot: LogRow = { category: 'honeypot', severity: 'warning', at: 1, honeypot: { ip, user_agent: 'test', hits: 1, first_seen: 1, last_seen: 1 } }
      let finishUnblock!: (result: { removed: boolean }) => void
      vi.mocked(unblockHoneypot).mockReturnValueOnce(new Promise(resolve => { finishUnblock = resolve }))
      const { wrapper } = await render()
      request.mockResolvedValue(response({ entries: [honeypot], totals: null }))
      await wrapper.get('[data-testid="logs-tab-honeypot"]').trigger('click')
      await flushPromises()
      await wrapper.get('[data-row-key="honeypot:' + ip + '"]').trigger('click')
      await wrapper.get('[data-testid="log-action"]').trigger('click')
      request.mockResolvedValue(response({ totals: null }))
      if (list === 'is still loading') request.mockReturnValueOnce(pendingResponse().promise)
      await wrapper.get('[data-testid="logs-tab-audit"]').trigger('click')
      await flushPromises()
      request.mockResolvedValue(response({ totals: { audit: 2914, firewall: 0, honeypot: 117, encode: 19 } }))
      finishUnblock({ removed: true })
      await flushPromises()
      expect(request).toHaveBeenLastCalledWith(
        { ...first, category: 'audit', totals: true, ...(list === 'has loaded' ? { list: 'L1' } : {}) },
        expect.any(AbortSignal),
      )
      expect(wrapper.get('[data-testid="logs-tab-honeypot"]').text()).toBe('Honeypot 117')
      expect(wrapper.text()).toContain('Page 1 of')
      expect(wrapper.find('[data-row-key="honeypot:' + ip + '"]').exists()).toBe(false)
    },
  )

  it('asks for counts with Retry when the list of another tab failed before the unblock ended', async () => {
    const ip = '198.51.100.4'
    const honeypot: LogRow = { category: 'honeypot', severity: 'warning', at: 1, honeypot: { ip, user_agent: 'test', hits: 1, first_seen: 1, last_seen: 1 } }
    let finishUnblock!: (result: { removed: boolean }) => void
    vi.mocked(unblockHoneypot).mockReturnValueOnce(new Promise(resolve => { finishUnblock = resolve }))
    request.mockResolvedValueOnce(response({ entries: [honeypot] }))
    const { wrapper } = await render()
    await wrapper.get('[data-row-key="honeypot:' + ip + '"]').trigger('click')
    await wrapper.get('[data-testid="log-action"]').trigger('click')
    request.mockRejectedValueOnce(new Error('offline'))
    await wrapper.get('[data-testid="logs-tab-audit"]').trigger('click')
    await flushPromises()
    finishUnblock({ removed: true })
    await flushPromises()
    request.mockResolvedValue(response())
    await wrapper.findAll('button').find(button => button.text() === 'Retry')!.trigger('click')
    await flushPromises()
    expect(request).toHaveBeenLastCalledWith({ ...first, category: 'audit', totals: true }, expect.any(AbortSignal))
    await wrapper.get('[data-testid="logs-tab-encode"]').trigger('click')
    await flushPromises()
    expect(request).toHaveBeenLastCalledWith({ ...first, category: 'encode' }, expect.any(AbortSignal))
  })

  it('stays on the page being opened in another list when an address is unblocked', async () => {
    const ip = '198.51.100.4'
    const honeypot: LogRow = { category: 'honeypot', severity: 'warning', at: 1, honeypot: { ip, user_agent: 'test', hits: 1, first_seen: 1, last_seen: 1 } }
    let finishUnblock!: (result: { removed: boolean }) => void
    vi.mocked(unblockHoneypot).mockReturnValueOnce(new Promise(resolve => { finishUnblock = resolve }))
    request.mockResolvedValueOnce(response({ entries: [honeypot] }))
    const { wrapper } = await render()
    await wrapper.get('[data-row-key="honeypot:' + ip + '"]').trigger('click')
    await wrapper.get('[data-testid="log-action"]').trigger('click')
    request.mockResolvedValueOnce(response({ totals: null })).mockReturnValueOnce(pendingResponse().promise)
    await wrapper.get('[data-testid="logs-tab-audit"]').trigger('click')
    await flushPromises()
    await wrapper.get(NEXT).trigger('click')
    request.mockResolvedValueOnce(response()).mockResolvedValueOnce(pageTwo())
    finishUnblock({ removed: true })
    await flushPromises()
    expect(wrapper.text()).toContain('Page 2 of 3')
    expect(request.mock.calls.slice(-2).map(([params]) => [params.category, params.totals, params.cursor]))
      .toEqual([['audit', true, undefined], ['audit', undefined, 'C1']])
  })

  it('asks for counts again when the filters change while the page reloads after unblocking', async () => {
    const ip = '198.51.100.4'
    const honeypot: LogRow = { category: 'honeypot', severity: 'warning', at: 1, honeypot: { ip, user_agent: 'test', hits: 1, first_seen: 1, last_seen: 1 } }
    vi.mocked(unblockHoneypot).mockResolvedValueOnce({ removed: true })
    const { wrapper } = await render()
    request.mockResolvedValue(response({ entries: [honeypot], totals: null }))
    await wrapper.get('[data-testid="logs-tab-honeypot"]').trigger('click')
    await flushPromises()
    await wrapper.get('[data-row-key="honeypot:' + ip + '"]').trigger('click')
    request.mockReturnValueOnce(pendingResponse().promise)
    await wrapper.get('[data-testid="log-action"]').trigger('click')
    await flushPromises()
    request.mockResolvedValue(response({ totals: { audit: 2914, firewall: 0, honeypot: 117, encode: 19 } }))
    await wrapper.get('[data-testid="logs-tab-encode"]').trigger('click')
    await flushPromises()
    expect(request).toHaveBeenLastCalledWith({ ...first, category: 'encode', totals: true }, expect.any(AbortSignal))
    expect(wrapper.get('[data-testid="logs-tab-honeypot"]').text()).toBe('Honeypot 117')
    await wrapper.get('[data-testid="logs-tab-audit"]').trigger('click')
    await flushPromises()
    expect(request).toHaveBeenLastCalledWith({ ...first, category: 'audit' }, expect.any(AbortSignal))
  })

  it('omits a source from stored counts when it first fails on a later page', async () => {
    const totals = { audit: 105, firewall: 25 }
    request.mockResolvedValueOnce(response({ totals }))
      .mockResolvedValueOnce(pageTwo({
        list: 'L2',
        failed: [{ category: 'firewall', error: 'Could not load firewall.' }],
      }))
      .mockResolvedValueOnce(response({ totals }))
    const { wrapper } = await render()
    const firewall = () => wrapper.get('[data-testid="logs-tab-firewall"]').text()
    expect(firewall()).toBe('Firewall 25')
    await wrapper.get(NEXT).trigger('click')
    await flushPromises()
    expect(firewall()).toBe('Firewall')
    expect(wrapper.text()).toContain('105 log entries')
    await wrapper.get(PREVIOUS).trigger('click')
    expect(firewall()).toBe('Firewall')
    await wrapper.get('[data-testid="logs-source-retry-firewall"]').trigger('click')
    await flushPromises()
    expect(firewall()).toBe('Firewall 25')
    expect(wrapper.text()).toContain('130 log entries')
  })

  it.each([
    ['its own tab', 'firewall', { ...first, category: 'firewall', totals: true }],
    ['All', 'all', { ...first, totals: true }],
  ])('asks for a missing count again only where the source is shown: %s', async (_, tab, asked) => {
    const counted = { audit: 105, honeypot: 0, encode: 0 }
    request.mockResolvedValueOnce(response({
      totals: counted, failed: [{ category: 'firewall', error: 'Could not load firewall.' }],
    })).mockResolvedValueOnce(response({ list: 'L2', totals: null }))
      .mockResolvedValue(response({ list: 'L3', totals: { ...counted, firewall: 25 } }))
    const { wrapper } = await render()
    await wrapper.get('[data-testid="logs-tab-audit"]').trigger('click')
    await flushPromises()
    expect(request).toHaveBeenLastCalledWith({ ...first, category: 'audit' }, expect.any(AbortSignal))
    await wrapper.get(`[data-testid="logs-tab-${tab}"]`).trigger('click')
    await flushPromises()
    expect(request).toHaveBeenLastCalledWith(asked, expect.any(AbortSignal))
    expect(wrapper.get('[data-testid="logs-tab-firewall"]').text()).toBe('Firewall 25')
    expect(wrapper.text()).toContain('130 log entries')
    await wrapper.get('[data-testid="logs-tab-encode"]').trigger('click')
    await flushPromises()
    expect(request).toHaveBeenLastCalledWith({ ...first, category: 'encode' }, expect.any(AbortSignal))
  })

  it('does not say that there are no entries yet next to a source error', async () => {
    request.mockResolvedValueOnce(response({
      entries: [], total: 0, totals: { audit: 0, honeypot: 0, encode: 0 }, next_cursor: null,
      failed: [{ category: 'firewall', error: 'Something went wrong on the server.' }],
    }))
    const { wrapper } = await render()
    expect(wrapper.find('[data-testid="logs-source-failed-firewall"]').exists()).toBe(true)
    expect(wrapper.text()).not.toContain('No log entries yet.')
  })

  it.each([1, 2])('replays page %i with the latest list token after a source failed on page 2', async page => {
    const ip = '198.51.100.4'
    const honeypot: LogRow = { category: 'honeypot', severity: 'warning', at: 1, honeypot: { ip, user_agent: 'test', hits: 1, first_seen: 1, last_seen: 1 } }
    request.mockResolvedValueOnce(response({ entries: page === 1 ? [honeypot, ...rows(49)] : rows(50) }))
      .mockResolvedValueOnce(pageTwo({
        entries: page === 2 ? [honeypot, ...rows(49, 51)] : rows(50, 51),
        list: 'L2',
        failed: [{ category: 'firewall', error: 'Something went wrong on the server.' }],
      }))
      .mockResolvedValueOnce(response({ list: 'L2', totals: { audit: 2914, honeypot: 117, encode: 19 } }))
      .mockResolvedValueOnce(pageTwo({ list: 'L2' }))
    const { wrapper } = await render()
    await wrapper.get(NEXT).trigger('click')
    await flushPromises()
    await wrapper.get(PREVIOUS).trigger('click')
    if (page === 2) await wrapper.get(NEXT).trigger('click')
    expect(request).toHaveBeenCalledTimes(2)
    await wrapper.get('[data-row-key="honeypot:' + ip + '"]').trigger('click')
    await wrapper.get('[data-testid="log-action"]').trigger('click')
    await flushPromises()
    const replay = page === 1 ? { ...first, list: 'L2', totals: true } : { ...next, list: 'L2' }
    expect(request).toHaveBeenLastCalledWith(replay, expect.any(AbortSignal))
    expect(wrapper.find('[data-testid="logs-source-failed-firewall"]').exists()).toBe(true)
  })

  it.each(['already shown', 'still loading'])(
    'removes an unblocked IP from an overlapping filter result %s',
    async state => {
      const ip = '198.51.100.4'
      const honeypot: LogRow = { category: 'honeypot', severity: 'warning', at: 1, honeypot: { ip, user_agent: 'test', hits: 1, first_seen: 1, last_seen: 1 } }
      const other: LogRow = { ...honeypot, honeypot: { ...honeypot.honeypot, ip: '198.51.100.5' } }
      const row = '[data-row-key="honeypot:' + ip + '"]'
      const firstPage = response({ entries: [honeypot, other], total: 2, next_cursor: null })
      const secondPage = response({ ...firstPage, list: 'L2', totals: null })
      const overlappingRequest = pendingResponse()
      const afterUnblock = response({ ...firstPage, list: 'L2', entries: [other], total: 1 })
      let finishUnblock!: (result: { removed: boolean }) => void
      vi.mocked(unblockHoneypot).mockReturnValueOnce(new Promise(resolve => { finishUnblock = resolve }))
      request.mockResolvedValueOnce(firstPage).mockReturnValueOnce(overlappingRequest.promise)
        .mockResolvedValueOnce(afterUnblock)
        .mockResolvedValueOnce(response({ ...secondPage, list: 'L3', entries: [{ ...honeypot, at: 2 }, other] }))

      const { wrapper } = await render()
      await wrapper.get(row).trigger('click')
      await wrapper.get('[data-testid="log-action"]').trigger('click')
      await wrapper.get('[data-testid="logs-tab-honeypot"]').trigger('click')
      await flushPromises()
      expect(request).toHaveBeenLastCalledWith({ ...first, category: 'honeypot' }, expect.any(AbortSignal))

      if (state === 'already shown') {
        overlappingRequest.resolve(secondPage)
        await flushPromises()
        expect(wrapper.find(row).exists()).toBe(true)
      }
      finishUnblock({ removed: true })
      await flushPromises()
      if (state === 'still loading') {
        overlappingRequest.resolve(secondPage)
        await flushPromises()
      }
      expect(wrapper.find(row).exists()).toBe(false)
      expect(wrapper.get('[data-row-key]').text()).toContain('198.51.100.5')
      expect(request).toHaveBeenCalledTimes(3)

      wrapper.getComponent(OptionSelect).vm.$emit('update:modelValue', '90')
      await flushPromises()
      expect(wrapper.find(row).exists()).toBe(true)
    },
  )
})

describe('Logs destination links and controls', () => {
  it('initializes search from a destination link and follows query navigation', async () => {
    const { wrapper, router } = await render('/admin/logs?category=audit&search=absent')
    expect(request).toHaveBeenLastCalledWith({ ...first, category: 'audit', q: 'absent', totals: true }, expect.any(AbortSignal))
    await router.push('/admin/logs?category=firewall&search=203.0.113.5')
    await flushPromises()
    expect(request).toHaveBeenCalledTimes(2)
    expect(request).toHaveBeenLastCalledWith({ ...first, category: 'firewall', q: '203.0.113.5' }, expect.any(AbortSignal))
    expect(wrapper.get<HTMLInputElement>(SEARCH).element.value).toBe('203.0.113.5')
  })

  it('takes the first valid URL category and preserves unrelated query state', async () => {
    const { wrapper, router } = await render('/admin/logs?category=unknown,audit,firewall&from=settings')
    expect(request).toHaveBeenLastCalledWith({ ...first, category: 'audit', totals: true }, expect.any(AbortSignal))
    await wrapper.get('[data-testid="logs-tab-honeypot"]').trigger('click')
    await flushPromises()
    expect(router.currentRoute.value.query).toEqual({ category: 'honeypot', from: 'settings' })
    await wrapper.get('[data-testid="logs-tab-all"]').trigger('click')
    await flushPromises()
    expect(router.currentRoute.value.query).toEqual({ from: 'settings' })
  })

  it('opens a direct honeypot link with the 30-day window', async () => {
    await render('/admin/logs?category=honeypot')
    expect(request).toHaveBeenLastCalledWith({ ...first, days: 30, category: 'honeypot', totals: true }, expect.any(AbortSignal))
  })

  it('keeps compact responsive padding and the filters in the table toolbar', async () => {
    const { wrapper } = await render()
    expect(wrapper.get('[data-testid="logs-content"]').classes()).toEqual(expect.arrayContaining(['p-4', 'sm:p-8']))
    const toolbar = wrapper.get('.table-card')
    expect(toolbar.findComponent(MultiSelect).exists()).toBe(true)
    expect(toolbar.findComponent(OptionSelect).exists()).toBe(true)
    expect(toolbar.find(SEARCH).exists()).toBe(true)
  })
})
