import { describe, it, expect, vi, beforeEach } from 'vitest'
import { mount, config, flushPromises } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'

const startPasskeyRegistration = vi.fn()
const finishPasskeyRegistration = vi.fn()
const startTotpSetup = vi.fn()
const confirmTotpSetup = vi.fn()

vi.mock('@/api/client', () => ({
  startPasskeyRegistration: (...a: unknown[]) => startPasskeyRegistration(...a),
  finishPasskeyRegistration: (...a: unknown[]) => finishPasskeyRegistration(...a),
  startTotpSetup: (...a: unknown[]) => startTotpSetup(...a),
  confirmTotpSetup: (...a: unknown[]) => confirmTotpSetup(...a),
}))

const startRegistration = vi.fn()
vi.mock('@simplewebauthn/browser', () => ({
  startRegistration: (...a: unknown[]) => startRegistration(...a),
}))

const push = vi.fn()
vi.mock('vue-router', () => ({
  useRouter: () => ({ push }),
}))

import MfaSetupPage from './MfaSetupPage.vue'

config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]

beforeEach(() => {
  startPasskeyRegistration.mockReset().mockResolvedValue({ state_id: 's1', options: { publicKey: {} } })
  finishPasskeyRegistration.mockReset().mockResolvedValue({ id: 1, name: 'Key', created_at: 0, last_used_at: null })
  startTotpSetup.mockReset().mockResolvedValue({ secret: 'ABC123', otpauth_uri: 'otpauth://totp/x' })
  confirmTotpSetup.mockReset().mockResolvedValue(undefined)
  startRegistration.mockReset().mockResolvedValue({ id: 'cred1' })
  push.mockReset()
})

describe('MfaSetupPage', () => {
  it('renders both enrollment options', () => {
    const w = mount(MfaSetupPage)
    expect(w.text()).toContain('Set up a passkey')
    expect(w.text()).toContain('Set up an authenticator app')
  })

  it('Add passkey reveals the name form; Cancel hides it', async () => {
    const w = mount(MfaSetupPage)
    await w.findAll('button').find(b => b.text().includes('Add passkey'))!.trigger('click')
    expect(w.find('input[placeholder*="Passkey name"]').exists()).toBe(true)

    await w.findAll('button').find(b => b.text() === 'Cancel')!.trigger('click')
    expect(w.find('input[placeholder*="Passkey name"]').exists()).toBe(false)
  })

  it('registering a passkey (via usePasskeyEnrollment) redirects to / on success', async () => {
    const w = mount(MfaSetupPage)
    await w.findAll('button').find(b => b.text().includes('Add passkey'))!.trigger('click')
    await w.find('input[placeholder*="Passkey name"]').setValue('MacBook')
    await w.find('form').trigger('submit.prevent')
    await flushPromises()

    expect(finishPasskeyRegistration).toHaveBeenCalledWith('s1', 'MacBook', { id: 'cred1' })
    expect(push).toHaveBeenCalledWith('/')
  })

  it('TOTP setup (via useTotpEnrollment) shows the secret and code field, then redirects on confirm', async () => {
    const w = mount(MfaSetupPage)
    const setupBtn = w.findAll('button').find(b => b.text().includes('Set up authenticator'))!
    await setupBtn.trigger('click')
    await flushPromises()

    expect(w.text()).toContain('ABC123')
    const codeInput = w.find('input[placeholder="000000"]')
    expect(codeInput.exists()).toBe(true)

    await codeInput.setValue('123456')
    await w.findAll('form').find(f => f.find('input[placeholder="000000"]').exists())!.trigger('submit.prevent')
    await flushPromises()

    expect(confirmTotpSetup).toHaveBeenCalledWith('123456')
    expect(push).toHaveBeenCalledWith('/')
  })

  it('"Start over" resets the TOTP flow back to idle', async () => {
    const w = mount(MfaSetupPage)
    await w.findAll('button').find(b => b.text().includes('Set up authenticator'))!.trigger('click')
    await flushPromises()
    expect(w.text()).toContain('ABC123')

    await w.findAll('button').find(b => b.text().includes('Start over'))!.trigger('click')
    expect(w.text()).not.toContain('ABC123')
    expect(w.findAll('button').some(b => b.text().includes('Set up authenticator'))).toBe(true)
  })
})
