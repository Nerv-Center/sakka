import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { createMemoryHistory, createRouter } from 'vue-router'

vi.mock('@/composables/useAuth', () => ({ useAuth: () => ({ loadUser: vi.fn() }) }))
vi.mock('@/api/client', () => ({ listReadablePosts: vi.fn(async () => []), listSpaces: vi.fn(async () => []) }))
const modalOpen = vi.hoisted(() => ({ value: false }))
vi.mock('@/utils/modal-dialog', () => ({ isModalDialogOpen: () => modalOpen.value }))

import App from './App.vue'
import { useCommandPalette } from '@/composables/useCommandPalette'

enableAutoUnmount(afterEach)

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
