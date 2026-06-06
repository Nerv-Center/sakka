import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest'
import { mount, flushPromises, enableAutoUnmount } from '@vue/test-utils'

vi.mock('vue-router', () => ({ useRouter: () => ({ push: vi.fn() }) }))

const user: { value: Record<string, unknown> | null } = { value: { role: 'admin', username: 'flynn', display_name: 'Flynn' } }
vi.mock('@/composables/useAuth', () => ({ useAuth: () => ({ user }) }))

const setMode = vi.fn()
vi.mock('@/composables/useAdminTheme', () => ({
  useAdminTheme: () => ({ mode: { value: 'auto' }, resolvedMode: { value: 'light' }, setMode }),
}))

vi.mock('@/api/client', () => ({
  listSpaces: vi.fn(),
  getMySpacePermission: vi.fn(),
}))

import HybridShell from './HybridShell.vue'
import { listSpaces, getMySpacePermission } from '@/api/client'

enableAutoUnmount(afterEach)

const SPACES = [
  { slug: 'alpha', name: 'Alpha', space_type: 'blog', description: 'A' },
  { slug: 'beta', name: 'Beta', space_type: 'wiki', description: 'B' },
]

// Stub the heavy panels — we test the shell (rail + levels + tab gating + launcher),
// not the panel internals (those load their own data).
const stubs = {
  HomePanel: true, OverviewPanel: true, PostsPanel: true,
  MediaPanel: true, SettingsPanel: true, SpacesPanel: true, WritePanel: true,
}
const mountShell = () => mount(HybridShell, { global: { stubs } })

beforeEach(() => {
  vi.clearAllMocks()
  user.value = { role: 'admin', username: 'flynn', display_name: 'Flynn' }
  vi.mocked(listSpaces).mockResolvedValue(SPACES as never)
  vi.mocked(getMySpacePermission).mockResolvedValue(
    { role: 'space-admin', can_read: true, can_write: true, space_visibility: 'public' } as never,
  )
})

describe('HybridShell', () => {
  it('renders the scope rail from the real spaces', async () => {
    const w = mountShell()
    await flushPromises()
    expect(w.find('[data-testid="ng-rail-house"]').exists()).toBe(true)
    expect(w.find('[data-testid="ng-rail-space-alpha"]').exists()).toBe(true)
    expect(w.find('[data-testid="ng-rail-space-beta"]').exists()).toBe(true)
  })

  it('defaults to the house with global tabs (admin sees Settings)', async () => {
    const w = mountShell()
    await flushPromises()
    expect(w.find('[data-testid="ng-tab-home"]').exists()).toBe(true)
    expect(w.find('[data-testid="ng-tab-spaces"]').exists()).toBe(true)
    expect(w.find('[data-testid="ng-tab-settings"]').exists()).toBe(true)
  })

  it('hides the house Settings tab for non-admins', async () => {
    user.value = { role: 'user', username: 'bob' }
    const w = mountShell()
    await flushPromises()
    expect(w.find('[data-testid="ng-tab-home"]').exists()).toBe(true)
    expect(w.find('[data-testid="ng-tab-settings"]').exists()).toBe(false)
  })

  it('entering a space shows space tabs + the per-space role chip', async () => {
    const w = mountShell()
    await flushPromises()
    await w.find('[data-testid="ng-rail-space-beta"]').trigger('click')
    await flushPromises()
    expect(w.find('[data-testid="ng-tab-overview"]').exists()).toBe(true)
    expect(w.find('[data-testid="ng-tab-write"]').exists()).toBe(true) // space-admin can write
    expect(w.find('[data-testid="ng-role-chip"]').text().toLowerCase()).toContain('space-admin')
  })

  it('hides the Write tab when the caller cannot write the space', async () => {
    user.value = { role: 'user', username: 'bob' }
    vi.mocked(getMySpacePermission).mockResolvedValue(
      { role: 'reader', can_read: true, can_write: false, space_visibility: 'public' } as never,
    )
    const w = mountShell()
    await flushPromises()
    await w.find('[data-testid="ng-rail-space-alpha"]').trigger('click')
    await flushPromises()
    expect(w.find('[data-testid="ng-tab-overview"]').exists()).toBe(true)
    expect(w.find('[data-testid="ng-tab-write"]').exists()).toBe(false)
  })

  it('opens the ⌘K launcher', async () => {
    const w = mountShell()
    await flushPromises()
    expect(w.find('[data-testid="ng-launcher-input"]').exists()).toBe(false)
    await w.find('[data-testid="ng-jump"]').trigger('click')
    await flushPromises()
    expect(w.find('[data-testid="ng-launcher-input"]').exists()).toBe(true)
  })
})
