import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import { HttpError } from '@/api/http-error'
import * as api from '@/api/investigations'
import InvestigationsPage from './InvestigationsPage.vue'
import { formatDateTime } from '@/utils/time-format'

vi.mock('@/api/investigations', () => ({
  listInvestigations: vi.fn(), prepareInvestigation: vi.fn(), createInvestigation: vi.fn(),
  getInvestigation: vi.fn(), getInvestigationPost: vi.fn(), getInvestigationFile: vi.fn(), endInvestigation: vi.fn(),
}))
const now = 1_790_000_000
const grant = {
  id: 'grant-1', actor_name: 'moderator', actor_user_id: 1, reason: 'Report 817: review the reported post',
  reference: { kind: 'post' as const, space: 'archive', category: 'reports', slug: '817' },
  canonical_reference: '/blogs/archive/reports/817/', created_at: now, expires_at: now + 3600,
  ended_at: null, status: 'active' as const, server_now: now, views: 0,
}
const prepared = { reference: grant.reference, canonical_reference: grant.canonical_reference, expires_at: now + 3600, server_now: now }
enableAutoUnmount(afterEach)
beforeEach(() => {
  vi.resetAllMocks()
  vi.useFakeTimers()
  vi.mocked(api.listInvestigations).mockResolvedValue({ grants: [], server_now: now })
  vi.mocked(api.prepareInvestigation).mockResolvedValue(prepared)
  vi.mocked(api.createInvestigation).mockResolvedValue(grant)
  vi.mocked(api.getInvestigation).mockResolvedValue(grant)
  vi.mocked(api.getInvestigationPost).mockResolvedValue({ title: 'Reported text', date: '2026-10-26', body: '<script>private fixture</script>', reference: grant.reference })
  vi.mocked(api.endInvestigation).mockImplementation(async () => {
    vi.mocked(api.getInvestigation).mockResolvedValue({ ...grant, status: 'revoked', ended_at: now + 1, server_now: now + 1 })
  })
})
afterEach(() => { vi.useRealTimers(); vi.clearAllMocks(); document.body.innerHTML = '' })
async function page() {
  const wrapper = mount(InvestigationsPage, { attachTo: document.body, global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })] } })
  await flushPromises()
  return wrapper
}
async function prepare(wrapper: Awaited<ReturnType<typeof page>>) {
  await wrapper.get('input[name="url"]').setValue(grant.canonical_reference)
  await wrapper.get('textarea[name="reason"]').setValue(grant.reason)
  await wrapper.get('form').trigger('submit')
  await flushPromises()
}
async function confirm() {
  ;(document.querySelector('[data-confirm-access]') as HTMLButtonElement).click()
  await flushPromises()
}
describe('investigation access flow', () => {
  it('prepares without creating or reading, focuses Cancel, and retains inputs on cancel', async () => {
    const wrapper = await page()
    await prepare(wrapper)
    expect(api.prepareInvestigation).toHaveBeenCalledWith(grant.canonical_reference, expect.any(AbortSignal))
    expect(api.createInvestigation).not.toHaveBeenCalled()
    expect(api.getInvestigationPost).not.toHaveBeenCalled()
    expect(document.activeElement?.textContent).toBe('Cancel')
    ;(document.querySelector('[data-cancel-access]') as HTMLButtonElement).click()
    await flushPromises()
    expect((wrapper.get('textarea').element as HTMLTextAreaElement).value).toBe(grant.reason)
    expect(document.querySelector('dialog')).toBeNull()
  })
  it('links validation errors to retained fields and focuses the summary', async () => {
    const wrapper = await page()
    await wrapper.get('form').trigger('submit')
    await flushPromises()
    const summary = wrapper.get('[data-error-summary]')
    expect(document.activeElement).toBe(summary.element)
    expect(summary.findAll('a')).toHaveLength(2)
    expect(wrapper.get('input').attributes('aria-invalid')).toBe('true')
    expect(api.prepareInvestigation).not.toHaveBeenCalled()
  })
  it('creates only after confirmation and displays post source as inert read-only text', async () => {
    const wrapper = await page()
    await prepare(wrapper); await confirm()
    expect(api.createInvestigation).toHaveBeenCalledWith({ url: grant.canonical_reference, reason: grant.reason, expires_at: prepared.expires_at }, expect.any(AbortSignal))
    expect(wrapper.get('[data-private-content]').text()).toContain('<script>private fixture</script>')
    expect(wrapper.find('[data-private-content] script').exists()).toBe(false)
    expect(wrapper.find('[contenteditable], [data-private-content] textarea').exists()).toBe(false)
  })
  it('retains the request and reports an ambiguous creation failure without claiming it was unsaved', async () => {
    vi.mocked(api.createInvestigation).mockRejectedValueOnce(new Error('Connection lost'))
    const wrapper = await page()
    await prepare(wrapper); await confirm()
    expect(wrapper.text()).toContain('Check My access grants before trying again.')
    expect((wrapper.get('textarea').element as HTMLTextAreaElement).value).toBe(grant.reason)
    expect(api.getInvestigationPost).not.toHaveBeenCalled()
  })
  it('clears content when access ends and refreshes history', async () => {
    const wrapper = await page()
    await prepare(wrapper); await confirm()
    await wrapper.get('[data-end-access]').trigger('click'); await flushPromises()
    expect(api.endInvestigation).toHaveBeenCalledWith(grant.id, expect.any(AbortSignal))
    expect(wrapper.find('[data-private-content]').exists()).toBe(false)
    expect(wrapper.text()).toContain('Access ended')
  })
  it('shows the recorded end time rather than the previous metadata clock', async () => {
    const wrapper = await page()
    await prepare(wrapper); await confirm()
    vi.mocked(api.getInvestigation).mockResolvedValueOnce({ ...grant, status: 'revoked', ended_at: now + 125, server_now: now + 125 })
    await wrapper.get('[data-end-access]').trigger('click'); await flushPromises()
    expect(api.getInvestigation).toHaveBeenCalledWith(grant.id, expect.any(AbortSignal))
    expect(wrapper.text()).toContain(formatDateTime(now + 125, 'en'))
  })
  it('clears content at the server deadline', async () => {
    vi.mocked(api.createInvestigation).mockResolvedValueOnce({ ...grant, expires_at: now + 2 })
    const wrapper = await page()
    await prepare(wrapper); await confirm()
    await vi.advanceTimersByTimeAsync(2100)
    expect(wrapper.find('[data-private-content]').exists()).toBe(false)
    expect(wrapper.text()).toContain('Access expired')
  })
  it('reserves the precision interval of the whole-second server clock', async () => {
    vi.mocked(api.createInvestigation).mockResolvedValueOnce({ ...grant, expires_at: now + 2 })
    const wrapper = await page()
    await prepare(wrapper); await confirm()
    expect(wrapper.find('[data-private-content]').exists()).toBe(true)
    await vi.advanceTimersByTimeAsync(1100)
    expect(wrapper.find('[data-private-content]').exists()).toBe(false)
  })
  it('never mounts a late content response after expiry', async () => {
    let resolve!: (value: Awaited<ReturnType<typeof api.getInvestigationPost>>) => void
    vi.mocked(api.createInvestigation).mockResolvedValueOnce({ ...grant, expires_at: now + 2 })
    vi.mocked(api.getInvestigationPost).mockReturnValueOnce(new Promise(r => { resolve = r }))
    const wrapper = await page()
    await prepare(wrapper); await confirm()
    expect(api.getInvestigationPost).toHaveBeenCalledTimes(1)
    await vi.advanceTimersByTimeAsync(1100)
    resolve({ title: 'Late secret', date: '', body: 'must stay absent', reference: grant.reference })
    await flushPromises()
    expect(wrapper.text()).not.toContain('must stay absent')
    expect(wrapper.find('[data-private-content]').exists()).toBe(false)
  })
  it('refreshes current authority and clears content when permission is lost', async () => {
    const wrapper = await page()
    await prepare(wrapper); await confirm()
    vi.mocked(api.getInvestigation).mockRejectedValueOnce(new HttpError('Access denied', 403))
    await vi.advanceTimersByTimeAsync(15_100)
    await flushPromises()
    expect(wrapper.find('[data-private-content]').exists()).toBe(false)
    expect(wrapper.text()).toContain('Access denied')
  })
  it.each([['changed', 'Content changed'], ['revoked', 'Access ended']] as const)('shows the current %s record when content delivery is refused', async (status, label) => {
    vi.mocked(api.getInvestigationPost).mockRejectedValueOnce(new HttpError('Grant unavailable', 410))
    vi.mocked(api.getInvestigation).mockResolvedValueOnce({ ...grant, status, ended_at: now + 1 })
    const wrapper = await page()
    await prepare(wrapper); await confirm()
    expect(wrapper.find('[data-private-content]').exists()).toBe(false)
    expect(wrapper.get('.inv-closed h2').text()).toBe(label)
  })
  it('blocks double confirmation while creation is pending', async () => {
    vi.mocked(api.createInvestigation).mockReturnValueOnce(new Promise(() => {}))
    const wrapper = await page()
    await prepare(wrapper); await confirm(); await confirm()
    expect(api.createInvestigation).toHaveBeenCalledTimes(1)
    expect((document.querySelector('[data-confirm-access]') as HTMLButtonElement).disabled).toBe(true)
  })
  it('clears content on a failed end request and offers a retry without claiming access ended', async () => {
    vi.mocked(api.endInvestigation).mockRejectedValueOnce(new Error('offline'))
    const wrapper = await page()
    await prepare(wrapper); await confirm()
    await wrapper.get('[data-end-access]').trigger('click'); await flushPromises()
    expect(wrapper.find('[data-private-content]').exists()).toBe(false)
    expect(wrapper.text()).toContain('Could not end access. Try again.')
    expect(wrapper.text()).not.toContain('Access ended')
    await wrapper.get('[data-end-access]').trigger('click'); await flushPromises()
    expect(wrapper.text()).toContain('Access ended')
  })
  it('does not mount a late creation response after leaving the page', async () => {
    let resolve!: (value: typeof grant) => void
    vi.mocked(api.createInvestigation).mockReturnValueOnce(new Promise(r => { resolve = r }))
    const wrapper = await page()
    await prepare(wrapper); await confirm()
    wrapper.unmount()
    resolve(grant); await flushPromises()
    expect(api.getInvestigationPost).not.toHaveBeenCalled()
  })
})
