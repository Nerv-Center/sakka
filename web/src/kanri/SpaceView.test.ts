import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest'
import { mount, flushPromises, enableAutoUnmount } from '@vue/test-utils'
import { ref, computed } from 'vue'
import { createRouter, createMemoryHistory } from 'vue-router'
import { defineComponent } from 'vue'

// --- Mock useAuth ---
// SpaceView only reads `isAdmin` from useAuth.
const isAdminRef = ref(false)
vi.mock('@/composables/useAuth', () => ({
  useAuth: () => ({ isAdmin: computed(() => isAdminRef.value) }),
}))

// --- Mock @/api/client ---
// vi.mock is hoisted; import the mocked fns below after the mock declaration.
vi.mock('@/api/client', () => ({
  listSpaces: vi.fn(),
  getMySpacePermission: vi.fn(),
}))

import SpaceView from './SpaceView.vue'
import { listSpaces, getMySpacePermission } from '@/api/client'

enableAutoUnmount(afterEach)

// Full SpaceInfo shape (all fields) so the mock satisfies the type.
const ALPHA_SPACE = {
  slug: 'alpha',
  name: 'Alpha',
  space_type: 'wiki',
  description: '',
  theme: null,
  layout: null,
  cover: null,
  cover_display: null,
  cover_remix_id: null,
  visibility: 'public',
  default_visibility: null,
  default_license: null,
  backend_name: null,
  git_remote: null,
}

const ALPHA_PERM = {
  role: 'editor',
  can_write: true,
  can_read: true,
  space_visibility: 'public',
}

// Stub route component — all routes share it except SpaceView itself.
const Stub = defineComponent({ template: '<div />' })

/** Build a fresh router pre-navigated to a given path. */
function makeRouter(path: string) {
  const router = createRouter({
    history: createMemoryHistory(),
    routes: [
      {
        path: '/s/:space/:view?',
        component: SpaceView,
      },
      { path: '/kanri', component: Stub },
    ],
  })
  router.push(path)
  return router
}

async function mountView(path: string) {
  const router = makeRouter(path)
  await router.isReady()
  const wrapper = mount(SpaceView, {
    global: {
      plugins: [router],
      stubs: {
        OverviewPanel: true,
        PostsPanel: true,
        MediaPanel: true,
        WritePanel: true,
        SettingsPanel: true,
      },
    },
  })
  await flushPromises()
  return wrapper
}

beforeEach(() => {
  vi.clearAllMocks()
  isAdminRef.value = false
  vi.mocked(listSpaces).mockResolvedValue([ALPHA_SPACE] as never)
  vi.mocked(getMySpacePermission).mockResolvedValue(ALPHA_PERM as never)
})

describe('SpaceView', () => {
  it('renders PostsPanel for view=posts', async () => {
    const wrapper = await mountView('/s/alpha/posts')
    expect(wrapper.find('posts-panel-stub').exists()).toBe(true)
    expect(wrapper.find('overview-panel-stub').exists()).toBe(false)
  })

  it('defaults to OverviewPanel when no view param is provided', async () => {
    const wrapper = await mountView('/s/alpha')
    expect(wrapper.find('overview-panel-stub').exists()).toBe(true)
    expect(wrapper.find('posts-panel-stub').exists()).toBe(false)
  })

  it('renders SettingsPanel for view=settings', async () => {
    const wrapper = await mountView('/s/alpha/settings')
    expect(wrapper.find('settings-panel-stub').exists()).toBe(true)
    expect(wrapper.find('overview-panel-stub').exists()).toBe(false)
  })

  it('shows not-found state and a link to /kanri when space is missing', async () => {
    vi.mocked(listSpaces).mockResolvedValue([] as never)
    const wrapper = await mountView('/s/ghost/overview')
    // No panel stub should be present
    expect(wrapper.find('overview-panel-stub').exists()).toBe(false)
    expect(wrapper.find('posts-panel-stub').exists()).toBe(false)
    // The not-found copy should be visible
    expect(wrapper.text()).toContain('Space not found')
    // RouterLink to /kanri must exist
    const link = wrapper.find('a[href="/kanri"]')
    expect(link.exists()).toBe(true)
  })
})
