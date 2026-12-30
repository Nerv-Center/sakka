import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { createMemoryHistory, createRouter } from 'vue-router'

const auth = await vi.hoisted(async () => {
  const { ref } = await import('vue')
  return { loadUser: vi.fn(), checkFailedOnPage: ref(false) }
})
vi.mock('@/composables/useAuth', () => ({ useAuth: () => auth }))
vi.mock('@/components/auth/SignInCheckFailed.vue', async () => {
  const { h } = await import('vue')
  // defineAsyncComponent takes `default` only from an object marked as an ES module.
  return { __esModule: true, default: { render: () => h('div', { class: 'sign-in-check-failed' }) } }
})
vi.mock('@/api/client', () => ({ listSpaces: vi.fn(async () => []) }))
vi.mock('@/api/post-lists', () => ({ listEveryReadablePost: vi.fn(async () => []) }))
const modalOpen = vi.hoisted(() => ({ value: false }))
vi.mock('@/utils/modal-dialog', () => ({ isModalDialogOpen: () => modalOpen.value }))

import App from './App.vue'
import { useCommandPalette } from '@/composables/useCommandPalette'

enableAutoUnmount(afterEach)
beforeEach(() => { auth.checkFailedOnPage.value = false; auth.loadUser.mockClear() })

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

  it('asks who is signed in when it mounts', async () => {
    await render()
    expect(auth.loadUser).toHaveBeenCalledTimes(1)
  })

  it('shows SignInCheckFailed instead of the page and leaves the next request to it', async () => {
    auth.checkFailedOnPage.value = true
    const wrapper = await render()
    await flushPromises()
    expect(wrapper.find('.sign-in-check-failed').exists()).toBe(true)
    expect(wrapper.findComponent({ name: 'RouterView' }).exists()).toBe(false)
    expect(auth.loadUser).not.toHaveBeenCalled()
  })

  it('opens no command palette over it', async () => {
    auth.checkFailedOnPage.value = true
    await render()
    expect(pressCtrlK().defaultPrevented).toBe(false)
    await flushPromises()
    expect(paletteOpen.value).toBe(false)
  })
})
