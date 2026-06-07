import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest'
import { mount, flushPromises, enableAutoUnmount } from '@vue/test-utils'
import { ref } from 'vue'
import { createRouter, createMemoryHistory } from 'vue-router'
import { defineComponent } from 'vue'

// user ref lives at module scope so tests can mutate user.value.role.
// vi.mock is hoisted to the top of the file by vitest, but the factory
// closes over this variable, so the ref is shared with the mock.
const user = ref<{ role: string; username: string; display_name: string | null }>({
  role: 'admin',
  username: 'tester',
  display_name: null,
})
vi.mock('@/composables/useAuth', () => ({ useAuth: () => ({ user }) }))

const setMode = vi.fn()
vi.mock('@/composables/useAdminTheme', () => ({
  useAdminTheme: () => ({ mode: ref('dark'), resolvedMode: ref('dark'), setMode }),
}))

vi.mock('@/api/client', () => ({
  listSpaces: vi.fn(),
}))

import HybridShell from './HybridShell.vue'
import { listSpaces } from '@/api/client'

enableAutoUnmount(afterEach)

// Minimal SpaceInfo-compatible stubs (only the fields the shell reads).
const SPACES = [
  {
    slug: 'alpha', name: 'Alpha', space_type: 'wiki', description: '',
    theme: null, layout: null, cover: null, cover_display: null,
    cover_remix_id: null, visibility: 'public', default_visibility: null,
    default_license: null, backend_name: null, git_remote: null,
  },
  {
    slug: 'beta', name: 'Beta', space_type: 'blog', description: '',
    theme: null, layout: null, cover: null, cover_display: null,
    cover_remix_id: null, visibility: 'public', default_visibility: null,
    default_license: null, backend_name: null, git_remote: null,
  },
]

// Stub route component — all routes share it; we only care about shell chrome.
const Stub = defineComponent({ template: '<div />' })

/** Build a fresh router seeded to a given path with meta.atom. */
function makeRouter(path: string, atom?: string) {
  const router = createRouter({
    history: createMemoryHistory(),
    routes: [
      { path: '/admin/dashboard', component: Stub, meta: { atom: 'dashboard' } },
      { path: '/admin/themes',    component: Stub, meta: { atom: 'themes' } },
      { path: '/admin/posts',     component: Stub, meta: { atom: 'posts' } },
      ...(atom && ![ 'dashboard', 'themes', 'posts' ].includes(atom)
        ? [{ path, component: Stub, meta: { atom } }]
        : []),
    ],
  })
  router.push(path)
  return router
}

async function mountShell(path: string, atom?: string) {
  const router = makeRouter(path, atom)
  await router.isReady()
  const wrapper = mount(HybridShell, {
    global: {
      plugins: [router],
      stubs: { RouterView: true },
    },
  })
  await flushPromises()
  return wrapper
}

beforeEach(() => {
  vi.clearAllMocks()
  user.value = { role: 'admin', username: 'tester', display_name: null }
  vi.mocked(listSpaces).mockResolvedValue(SPACES as never)
})

describe('HybridShell', () => {
  it('renders the scope rail with the real spaces', async () => {
    const wrapper = await mountShell('/admin/dashboard')
    expect(wrapper.find('[data-testid="ng-rail-house"]').exists()).toBe(true)
    expect(wrapper.find('[data-testid="ng-rail-space-alpha"]').exists()).toBe(true)
    expect(wrapper.find('[data-testid="ng-rail-space-beta"]').exists()).toBe(true)
  })

  it('on an admin route, shows the Admin tab and the active view in the sub-nav', async () => {
    const wrapper = await mountShell('/admin/themes')
    expect(wrapper.find('[data-testid="ng-tab-admin"]').exists()).toBe(true)
    expect(wrapper.find('[data-testid="ng-tab-manage"]').exists()).toBe(true)
    expect(wrapper.find('[data-testid="ng-view-themes"]').classes()).toContain('on')
  })

  it('hides the Admin tab for a non-admin', async () => {
    user.value = { role: 'author', username: 'tester', display_name: null }
    const wrapper = await mountShell('/admin/posts')
    expect(wrapper.find('[data-testid="ng-tab-admin"]').exists()).toBe(false)
    expect(wrapper.find('[data-testid="ng-tab-manage"]').exists()).toBe(true)
  })

  it('opens the ⌘K launcher', async () => {
    const wrapper = await mountShell('/admin/dashboard')
    expect(wrapper.find('[data-testid="ng-launcher-input"]').exists()).toBe(false)
    await wrapper.find('[data-testid="ng-jump"]').trigger('click')
    expect(wrapper.find('[data-testid="ng-launcher-input"]').exists()).toBe(true)
  })

  it('⌘K launcher lists house views for an admin', async () => {
    const wrapper = await mountShell('/admin/dashboard')
    await wrapper.find('[data-testid="ng-jump"]').trigger('click')
    await wrapper.vm.$nextTick()
    const text = wrapper.find('.ng-launcher-list').text()
    expect(text).toContain('Themes')
    expect(text).toContain('Firewall')
  })
})
