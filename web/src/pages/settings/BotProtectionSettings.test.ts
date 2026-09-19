import { beforeEach, describe, expect, it, vi } from 'vitest'
import { config, flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
config.global.plugins = [createI18n({ legacy: false, locale: 'en', messages: { en } })]
vi.mock('@/api/client', () => ({
  getInstanceSettings: vi.fn(), patchInstanceSettings: vi.fn(), patchUserSettings: vi.fn(), patchSpaceSettings: vi.fn(),
  getSettings: vi.fn(), updateSettings: vi.fn(), listHoneypot: vi.fn(), unblockHoneypot: vi.fn(), getRobotsPreview: vi.fn(), verifyCanary: vi.fn(),
  triggerBuild: vi.fn(), lastRestartRequired: { value: [] },
}))
import { getInstanceSettings, getSettings, patchInstanceSettings, listHoneypot, getRobotsPreview } from '@/api/client'
import BotProtectionSettings from './BotProtectionSettings.vue'
const values = { 'crawler.policy': 'standard', 'crawler.seo_index': true, 'crawler.ai_robots': true, 'crawler.ai_403': false, 'crawler.ai_xrobots': true, 'crawler.honeypot': false, 'crawler.tarpit': false }
const mountPage = () => mount(BotProtectionSettings)
beforeEach(() => {
  vi.resetAllMocks()
  vi.mocked(getInstanceSettings).mockResolvedValue({ values: { ...values }, secrets_set: {} })
  vi.mocked(getSettings).mockResolvedValue({ runtime_settings: Object.fromEntries(Object.entries(values).map(([k,v])=>[k,String(v)])) } as never)
  vi.mocked(patchInstanceSettings).mockImplementation(async p => ({ values: p, restart_required: [] }))
  vi.mocked(listHoneypot).mockResolvedValue({ entries: [], total: 0 })
  vi.mocked(getRobotsPreview).mockResolvedValue({ robots_txt: 'User-agent: *', policy: 'standard' })
})
describe('bot protection row commits', () => {
  it('disables flags until Custom is confirmed, then saves one flag', async () => {
    const w = mountPage(); await flushPromises()
    const flag = w.get('[data-setting-id="crawler.honeypot"]')
    expect(flag.get('[role="switch"]').attributes('disabled')).toBeDefined()
    expect(w.get('[data-setting-id="bot-protection-flags"]').text()).toContain('Choose Custom')
    const custom = w.findAll('[role="radio"]').find(r=>r.text().includes('Custom'))!
    await custom.trigger('click'); await flushPromises()
    expect(patchInstanceSettings).toHaveBeenLastCalledWith({ 'crawler.policy': 'custom' })
    expect(flag.get('[role="switch"]').attributes('disabled')).toBeUndefined()
    await flag.get('[role="switch"]').trigger('click'); await flushPromises()
    expect(patchInstanceSettings).toHaveBeenLastCalledWith({ 'crawler.honeypot': true })
    expect(getRobotsPreview).toHaveBeenCalledTimes(3)
  })
  it('reverts a failed policy change without enabling flag controls', async () => {
    vi.mocked(patchInstanceSettings).mockRejectedValue(new Error('Policy refused'))
    const w = mountPage(); await flushPromises()
    await w.findAll('[role="radio"]').find(r=>r.text().includes('Custom'))!.trigger('click'); await flushPromises()
    expect(w.get('[data-setting-id="crawler.policy"]').text()).toContain('Policy refused')
    expect(w.get('[data-setting-id="crawler.honeypot"] [role="switch"]').attributes('disabled')).toBeDefined()
  })
  it('updates warning state after a custom flag commit', async () => {
    vi.mocked(getInstanceSettings).mockResolvedValue({ values: { ...values, 'crawler.policy': 'custom' }, secrets_set: {} })
    const w = mountPage(); await flushPromises()
    await w.get('[data-setting-id="crawler.seo_index"] [role="switch"]').trigger('click'); await flushPromises()
    expect(patchInstanceSettings).toHaveBeenLastCalledWith({ 'crawler.seo_index': false })
    expect(w.text()).toContain('Search engine indexing is disabled.')
  })
})
