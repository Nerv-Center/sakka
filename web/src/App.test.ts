import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { createMemoryHistory, createRouter } from 'vue-router'

const auth = await vi.hoisted(async () => {
  const { ref } = await import('vue')
  return { ensureLoaded: vi.fn(async () => {}), checkFailedOnPage: ref(false), user: ref({ id: 1, username: 'erik', display_name: null }), whoIsSignedIn: vi.fn() }
})
vi.mock('@/composables/useAuth', () => ({ useAuth: () => auth }))
vi.mock('@/components/auth/SignInCheckFailed.vue', async () => {
  const { h } = await import('vue')
  // defineAsyncComponent takes `default` only from an object marked as an ES module.
  return { __esModule: true, default: { render: () => h('div', { class: 'sign-in-check-failed' }) } }
})
vi.mock('@/components/OtherUserDialog.vue', () => ({ __esModule: true, default: { template: '<div class="other-user-dialog" />' } }))
vi.mock('@/api/client', () => ({ listSpaces: vi.fn(async () => []) }))
vi.mock('@/api/post-lists', () => ({ listEveryReadablePost: vi.fn(async () => []) }))
const modalOpen = vi.hoisted(() => ({ value: false }))
vi.mock('@/utils/modal-dialog', () => ({ isModalDialogOpen: () => modalOpen.value }))

import App from './App.vue'
import { nameAppUser, requestResponse } from '@/api/http-request'
import { useCommandPalette } from '@/composables/useCommandPalette'
import { useOtherUser } from '@/composables/useOtherUser'

enableAutoUnmount(afterEach)
beforeEach(() => { auth.checkFailedOnPage.value = false; auth.ensureLoaded.mockClear() })

const { paletteOpen } = useCommandPalette()

async function render() {
  // The writing surface: neither public nor a shell route, so App hosts the palette.
  const router = createRouter({ history: createMemoryHistory(), routes: [{ path: '/:path(.*)*', component: { template: '<div />' }, meta: { bareLayout: true } }] })
  await router.push('/write/example/general')
  await router.isReady()
  return mount(App, { global: { plugins: [router], stubs: { CommandPalette: true, HybridShell: true } } })
}

function pressCtrlK() {
  const event = new KeyboardEvent('keydown', { key: 'k', ctrlKey: true, bubbles: true, cancelable: true })
  document.dispatchEvent(event)
  return event
}

describe('App Ctrl+K', () => {
  beforeEach(() => { paletteOpen.value = false; modalOpen.value = false })

  it('opens the command palette', async () => {
    await render()
    expect(pressCtrlK().defaultPrevented).toBe(true)
    await flushPromises()
    expect(paletteOpen.value).toBe(true)
  })

  it('closes the open palette, itself a modal dialog', async () => {
    await render()
    paletteOpen.value = true
    modalOpen.value = true
    expect(pressCtrlK().defaultPrevented).toBe(true)
    expect(paletteOpen.value).toBe(false)
  })

  it('opens nothing behind another open modal dialog', async () => {
    await render()
    modalOpen.value = true
    expect(pressCtrlK().defaultPrevented).toBe(false)
    await flushPromises()
    expect(paletteOpen.value).toBe(false)
  })
})

describe('App after a failed sign-in check', () => {
  beforeEach(() => { paletteOpen.value = false; modalOpen.value = false })

  it('makes sure it knows who is signed in when it mounts', async () => {
    await render()
    expect(auth.ensureLoaded).toHaveBeenCalledTimes(1)
  })

  it('shows SignInCheckFailed instead of the page and leaves the next request to it', async () => {
    auth.checkFailedOnPage.value = true
    const wrapper = await render()
    await flushPromises()
    expect(wrapper.find('.sign-in-check-failed').exists()).toBe(true)
    expect(wrapper.findComponent({ name: 'RouterView' }).exists()).toBe(false)
    expect(auth.ensureLoaded).not.toHaveBeenCalled()
  })

  it('opens no command palette over it', async () => {
    auth.checkFailedOnPage.value = true
    await render()
    expect(pressCtrlK().defaultPrevented).toBe(false)
    await flushPromises()
    expect(paletteOpen.value).toBe(false)
  })
})

describe('App while another user is signed in', () => {
  const nora = { id: '2', name: 'Nora Lind', username: 'nora' }
  let mounts = 0
  async function renderPage() {
    const page = { mounted() { mounts++; requestResponse('/spaces').catch(() => {}) }, template: '<input>' }
    const router = createRouter({ history: createMemoryHistory(), routes: [{ path: '/:path(.*)*', component: page, meta: { bareLayout: true } }] })
    await router.push('/write/one')
    const wrapper = mount(App, { attachTo: document.body, global: { plugins: [router], stubs: { CommandPalette: true, HybridShell: true } } })
    await vi.waitFor(() => expect(wrapper.find('.other-user-dialog').exists()).toBe(true))
    return { wrapper, router }
  }
  const back = async () => {
    auth.whoIsSignedIn.mockResolvedValue({ id: '1', name: 'erik', username: 'erik' })
    window.dispatchEvent(new Event('focus'))
    await flushPromises()
  }
  beforeEach(() => {
    mounts = 0
    nameAppUser('1')
    // App loads the window's file when it mounts. Vitest does not answer a second import of a mocked file while the
    // first one runs, so the window opens after it.
    auth.whoIsSignedIn.mockImplementation(async () => { await vi.dynamicImportSettled(); return nora })
    vi.stubGlobal('fetch', vi.fn(async () => new Response(JSON.stringify({ error: 'A different user is signed in.', code: 'user_changed' }), { status: 401 })))
  })
  afterEach(() => { nameAppUser(null); vi.unstubAllGlobals() })

  it('opens the window over the page, which loads again once its user is back', async () => {
    const { wrapper } = await renderPage()
    expect(mounts).toBe(1)
    await back()
    expect(wrapper.find('.other-user-dialog').exists()).toBe(false)
    expect(mounts).toBe(2)
  })

  it('keeps a page with typed text as it is', async () => {
    const { wrapper } = await renderPage()
    await wrapper.get('input').setValue('Garden club')
    await back()
    expect(wrapper.get('input').element.value).toBe('Garden club')
    expect(mounts).toBe(1)
  })

  it('opens the closed window again on another page, not for another query of the same one', async () => {
    const { wrapper, router } = await renderPage()
    useOtherUser().closeWindow()
    await router.push('/write/one?tab=2'); await vi.dynamicImportSettled(); await flushPromises()
    expect(wrapper.find('.other-user-dialog').exists()).toBe(false)
    await router.push('/write/two')
    await vi.waitFor(() => expect(wrapper.find('.other-user-dialog').exists()).toBe(true))
  })
})
