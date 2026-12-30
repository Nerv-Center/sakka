import { describe, it, expect, vi, beforeEach } from 'vitest'
import { mount, flushPromises, config } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'

const api = vi.hoisted(() => ({
  startPasskeyAuthentication: vi.fn(),
  finishPasskeyAuthentication: vi.fn(),
  login: vi.fn(),
  checkBootstrapStatus: vi.fn(),
  registerAdmin: vi.fn(),
  getOidcProviders: vi.fn(),
  exchangeOidcCode: vi.fn(),
  verifyTotp: vi.fn(),
  getLoginTheme: vi.fn(),
}))
vi.mock('@/api/client', () => api)

const signInWithPasskey = vi.hoisted(() => vi.fn())
vi.mock('@/utils/webauthn', () => ({ signInWithPasskey }))

const router = vi.hoisted(() => ({ push: vi.fn(), replace: vi.fn() }))
const route = vi.hoisted(() => ({ path: '/login', query: {} as Record<string, string>, hash: '' }))
vi.mock('vue-router', () => ({ useRouter: () => router, useRoute: () => route }))

const loadUser = vi.hoisted(() => vi.fn())
vi.mock('@/composables/useAuth', async () => {
  const { ref } = await import('vue')
  return { useAuth: () => ({ user: ref({ id: 1, username: 'alice' }), loadUser }) }
})
vi.mock('@/bundles', () => ({ landingForUser: () => '/home' }))

import LoginPage from './LoginPage.vue'

config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]

const serverOptions = { publicKey: { challenge: '-_-_ECA', rpId: 'cms.example.com', allowCredentials: [] } }

beforeEach(() => {
  route.query = {}
  for (const fn of Object.values(api)) fn.mockReset()
  api.checkBootstrapStatus.mockResolvedValue({ needs_setup: false })
  api.getOidcProviders.mockResolvedValue([])
  api.getLoginTheme.mockResolvedValue(null)
  api.startPasskeyAuthentication.mockResolvedValue({ state_id: 's1', options: serverOptions })
  api.finishPasskeyAuthentication.mockResolvedValue({ user: { id: 1, username: 'alice' } })
  signInWithPasskey.mockReset().mockResolvedValue({ id: 'cred1' })
  loadUser.mockReset().mockResolvedValue(undefined)
  router.push.mockReset().mockResolvedValue(undefined)
  router.replace.mockReset().mockResolvedValue(undefined)
})

async function signInWithPasskeyButton() {
  const wrapper = mount(LoginPage, { global: { stubs: { AuthShell: { template: '<div><slot /></div>' } } } })
  await flushPromises()
  await wrapper.findAll('button').find(button => button.text() === 'Sign in with passkey')!.trigger('click')
  await flushPromises()
  return wrapper
}

describe('LoginPage passkey sign-in', () => {
  it("passes the server's options to the browser and the browser's assertion back to the server", async () => {
    const wrapper = await signInWithPasskeyButton()

    expect(signInWithPasskey).toHaveBeenCalledWith(serverOptions)
    expect(api.finishPasskeyAuthentication).toHaveBeenCalledWith('s1', { id: 'cred1' })
    expect(loadUser).toHaveBeenCalled()
    expect(router.push).toHaveBeenCalledWith('/home')
    expect(wrapper.find('.auth-error').exists()).toBe(false)
  })

  it('shows no error when the user cancels the browser prompt or it is aborted', async () => {
    signInWithPasskey.mockRejectedValue(new Error('Authentication ceremony was sent an abort signal'))
    const wrapper = await signInWithPasskeyButton()

    expect(api.finishPasskeyAuthentication).not.toHaveBeenCalled()
    expect(wrapper.find('.auth-error').exists()).toBe(false)
  })

  it("shows the browser's message when the sign-in fails", async () => {
    signInWithPasskey.mockRejectedValue(new Error('The operation either timed out or was not allowed.'))
    const wrapper = await signInWithPasskeyButton()

    expect(api.finishPasskeyAuthentication).not.toHaveBeenCalled()
    expect(wrapper.find('.auth-error').text()).toBe('The operation either timed out or was not allowed.')
    expect(router.push).not.toHaveBeenCalled()
  })
})

describe('LoginPage OIDC sign-in', () => {
  it.each([
    ['mfa_required', 'This network requires two-factor authentication. Contact an administrator.'],
    ['mfa_not_set_up', 'This account needs two-factor authentication to sign in from this network. Set it up on the server with: sakka setup totp USERNAME'],
  ])('says what a sign-in refused with %s needs', async (code, message) => {
    route.query = { oidc_error: code }
    const wrapper = mount(LoginPage, { global: { stubs: { AuthShell: { template: '<div><slot /></div>' } } } })
    await flushPromises()

    expect(wrapper.find('.auth-error').text()).toBe(message)
  })
})

describe('LoginPage brand mark', () => {
  it('shows the さ mark, hidden from screen readers', async () => {
    const wrapper = mount(LoginPage, { global: { stubs: { AuthShell: { template: '<div><slot /></div>' } } } })
    await flushPromises()
    const logo = wrapper.find('.logo')
    expect(logo.text()).toBe('さ')
    expect(logo.attributes('aria-hidden')).toBe('true')
  })
})
