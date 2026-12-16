import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'

// The pages are not under test: loading the real ones compiles their whole
// module graphs and takes longer than the test timeout.
vi.mock('@/kanri/NonAdminHome.vue', () => ({ default: { render: () => null } }))
vi.mock('@/pages/LoginPage.vue', () => ({ default: { render: () => null } }))

// The router and useAuth keep module-level state (the router's current route,
// the signed-in user). Reset the modules between tests so each starts from a
// fresh router that has not navigated yet. Import once while the file is
// collected, so transforming the module graph does not count against the first
// test's timeout.
await import('@/router')
beforeEach(() => { vi.resetModules() })
afterEach(() => { vi.unstubAllGlobals() })
enableAutoUnmount(afterEach)

type Answer = () => Promise<unknown>
const serverError = (status: number, error: string): Answer => async () => ({ ok: false, status, json: async () => ({ error }) })
const signedOut: Answer = async () => ({ ok: false, status: 401, json: async () => ({}) })
const signedIn: Answer = async () => ({
  ok: true,
  status: 200,
  json: async () => ({ id: 1, username: 'alice', role: 'user', display_name: null, default_bundle: null, public_contributions: false }),
})

/** Answers /api/auth/me in order and every other request with a 503, so the login theme falls back to the defaults. */
function stubServer(...answers: Answer[]) {
  const me = vi.fn(() => answers.shift()!())
  vi.stubGlobal('fetch', vi.fn(async (url: string) => (
    url === '/api/auth/me' ? me() : { ok: false, status: 503, json: async () => ({ error: 'unavailable' }) }
  )))
  return me
}

/** Opens /home in a fresh router and mounts the card on it, as App does after a failed check. */
async function openHome(signal: AbortSignal) {
  const { router } = await import('@/router')
  const { useAuth } = await import('@/composables/useAuth')
  const { default: SignInCheckFailed } = await import('./SignInCheckFailed.vue')
  signal.throwIfAborted()
  await router.push('/home')
  const i18n = createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })
  const wrapper = mount(SignInCheckFailed, { global: { plugins: [router, i18n] } })
  await flushPromises()
  return { router, auth: useAuth(), wrapper }
}

describe('SignInCheckFailed', () => {
  it('opens the page with the server error instead of sending a signed-in visitor to the sign-in page', async ({ signal }) => {
    stubServer(serverError(503, 'credential check unavailable'))
    const { router, auth, wrapper } = await openHome(signal)

    expect(router.currentRoute.value.path).toBe('/home')
    expect(auth.checkFailedOnPage.value).toBe(true)
    expect(wrapper.text()).toContain('Could not check your sign-in')
    expect(wrapper.find('.auth-error').text()).toBe('Server error 503: credential check unavailable')
  })

  it('says when the server could not be reached', async ({ signal }) => {
    stubServer(async () => { throw new TypeError('Failed to fetch') })
    const { wrapper } = await openHome(signal)

    expect(wrapper.find('.auth-error').text()).toBe('Could not reach the server')
  })

  it('continues to the page when Try again finds the user signed in', async ({ signal }) => {
    const me = stubServer(serverError(503, 'credential check unavailable'), signedIn)
    const { router, auth, wrapper } = await openHome(signal)

    await wrapper.find('button').trigger('click')
    await flushPromises()

    expect(me).toHaveBeenCalledTimes(2)
    expect(router.currentRoute.value.path).toBe('/home')
    expect(auth.user.value).toMatchObject({ username: 'alice' })
    expect(auth.checkFailedOnPage.value).toBe(false)
  })

  it('goes to the sign-in page when Try again finds no session', async ({ signal }) => {
    stubServer(serverError(503, 'credential check unavailable'), signedOut)
    const { router, auth, wrapper } = await openHome(signal)

    await wrapper.find('button').trigger('click')
    await flushPromises()

    expect(router.currentRoute.value.path).toBe('/login')
    expect(auth.checkFailedOnPage.value).toBe(false)
  })

  it('stays with the new error when Try again fails again, after one request', async ({ signal }) => {
    const me = stubServer(serverError(503, 'credential check unavailable'), serverError(500, 'internal error'))
    const { router, auth, wrapper } = await openHome(signal)

    await wrapper.find('button').trigger('click')
    await flushPromises()

    expect(me).toHaveBeenCalledTimes(2)
    expect(router.currentRoute.value.path).toBe('/home')
    expect(auth.checkFailedOnPage.value).toBe(true)
    expect(wrapper.find('.auth-error').text()).toBe('Server error 500: internal error')
  })

  it('reads Checking and is disabled while Try again runs', async ({ signal }) => {
    let answer!: (value: unknown) => void
    const me = stubServer(serverError(503, 'credential check unavailable'), () => new Promise(resolve => { answer = resolve }))
    const { wrapper } = await openHome(signal)

    await wrapper.find('button').trigger('click')
    await vi.waitFor(() => expect(me).toHaveBeenCalledTimes(2))
    expect(wrapper.find('button').text()).toBe('Checking…')
    expect(wrapper.find('button').attributes('disabled')).toBeDefined()

    answer(await serverError(503, 'credential check unavailable')())
    await flushPromises()
    expect(wrapper.find('button').text()).toBe('Try again')
    expect(wrapper.find('button').attributes('disabled')).toBeUndefined()
  })
})
