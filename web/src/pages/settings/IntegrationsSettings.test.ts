vi.mock('@/composables/useOperator', () => ({ useOperator: () => ({ isOperator: { value: true }, refreshOperator: async () => {} }) }))
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { config, flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
config.global.plugins = [createI18n({ legacy: false, locale: 'en', messages: { en } })]
vi.mock('@/api/client', () => ({
  getInstanceSettings: vi.fn(), patchInstanceSettings: vi.fn(), patchUserSettings: vi.fn(), patchSpaceSettings: vi.fn(),
  putInstanceSecret: vi.fn(), deleteInstanceSecret: vi.fn(), triggerBuild: vi.fn(), lastRestartRequired: { value: [] },
}))
import { getInstanceSettings, patchInstanceSettings, putInstanceSecret, deleteInstanceSecret } from '@/api/client'
import IntegrationsSettings from './IntegrationsSettings.vue'
const secrets = ['security.abuseipdb_key', 'security.crowdsec_key', 'security.getipintel_email']
const response = (set: Record<string, boolean> = {}) => ({ values: { 'geoip.mmdb_path': '/data/country.mmdb', 'security.crowdsec_url': 'https://example.com/v1', 'security.abuseipdb_daily_quota': 1000, 'security.getipintel_minute_quota': 15 }, secrets_set: set })
const mountPage = () => mount(IntegrationsSettings, { global: { stubs: { Teleport: true, RouterLink: true } } })
const row = (w: ReturnType<typeof mountPage>, key: string) => w.get(`[data-setting-id="${key}"]`)
beforeEach(() => {
  vi.resetAllMocks()
  vi.mocked(getInstanceSettings).mockResolvedValue(response())
  vi.mocked(patchInstanceSettings).mockResolvedValue({ values: {}, restart_required: [] })
  vi.mocked(putInstanceSecret).mockResolvedValue(response({ 'security.abuseipdb_key': true }))
  vi.mocked(deleteInstanceSecret).mockResolvedValue(response())
})
describe('integration rows', () => {
  it('loads scoped values and commits only the changed path, including clearing it', async () => {
    const w = mountPage(); await flushPromises()
    const field = row(w, 'geoip.mmdb_path').get('input')
    expect(field.element.value).toBe('/data/country.mmdb')
    await field.setValue('/new/country.mmdb'); await field.trigger('keydown', { key: 'Enter' }); await flushPromises()
    expect(patchInstanceSettings).toHaveBeenLastCalledWith({ 'geoip.mmdb_path': '/new/country.mmdb' })
    await field.setValue(''); await field.trigger('blur'); await flushPromises()
    expect(patchInstanceSettings).toHaveBeenLastCalledWith({ 'geoip.mmdb_path': '' })
  })
  it('reads CrowdSec URL from its scoped key and exposes quota controls', async () => {
    const w = mountPage(); await flushPromises()
    expect(row(w, 'security.crowdsec_url').get('input').element.value).toBe('https://example.com/v1')
    expect(row(w, 'security.abuseipdb_daily_quota').find('input').exists()).toBe(true)
    expect(row(w, 'security.getipintel_minute_quota').find('input').exists()).toBe(true)
    expect(w.find('[data-setting-id="geoip.blocked_countries"]').exists()).toBe(false)
  })
  it('uses only secrets_set for credential status and never exposes secret values', async () => {
    vi.mocked(getInstanceSettings).mockResolvedValue({ ...response(Object.fromEntries(secrets.map(k => [k, true]))), values: { 'security.abuseipdb_key': 'do-not-render' } })
    const w = mountPage(); await flushPromises()
    expect(w.findAll('[data-testid="secret-rotate"]')).toHaveLength(3)
    expect(w.findAll('[data-badge="secret"]')).toHaveLength(3)
    expect(w.text()).not.toContain('do-not-render')
    expect(w.text()).not.toContain('Connected')
  })
  it('sets credentials explicitly and reflects confirmed status', async () => {
    const w = mountPage(); await flushPromises()
    const secret = row(w, secrets[0]!)
    await secret.get('input').setValue('test-value')
    expect(putInstanceSecret).not.toHaveBeenCalled()
    await secret.get('[data-testid="secret-set"]').trigger('click'); await flushPromises()
    expect(putInstanceSecret).toHaveBeenCalledWith('security.abuseipdb_key', 'test-value')
    expect(secret.get('[data-badge="secret"]').text()).toBe('set')
    expect(patchInstanceSettings).not.toHaveBeenCalled()
  })
  it('keeps a failed credential write unset and shows the server error in its row', async () => {
    vi.mocked(putInstanceSecret).mockRejectedValue(new Error('Credential refused'))
    const w = mountPage(); await flushPromises()
    const secret = row(w, secrets[0]!)
    await secret.get('input').setValue('test-value'); await secret.get('[data-testid="secret-set"]').trigger('click'); await flushPromises()
    expect(secret.text()).toContain('Credential refused')
    expect(secret.find('[data-testid="secret-rotate"]').exists()).toBe(false)
  })
  it('requires confirmation to clear a credential and updates status after deletion', async () => {
    vi.mocked(getInstanceSettings).mockResolvedValue(response({ 'security.abuseipdb_key': true }))
    const w = mountPage(); await flushPromises()
    await row(w, secrets[0]!).get('[data-testid="secret-clear"]').trigger('click'); await flushPromises()
    expect(deleteInstanceSecret).not.toHaveBeenCalled()
    await w.get('[data-testid="confirm-modal-cancel"]').trigger('click'); await flushPromises()
    expect(deleteInstanceSecret).not.toHaveBeenCalled()
    await row(w, secrets[0]!).get('[data-testid="secret-clear"]').trigger('click'); await flushPromises()
    await w.get('[data-testid="confirm-modal-confirm"]').trigger('click'); await flushPromises()
    expect(deleteInstanceSecret).toHaveBeenCalledWith('security.abuseipdb_key')
    expect(row(w, secrets[0]!).find('[data-testid="secret-input"]').exists()).toBe(true)
  })
})
