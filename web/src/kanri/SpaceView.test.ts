import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest'
import { mount, flushPromises, enableAutoUnmount, config } from '@vue/test-utils'
import { ref, computed, h, onMounted } from 'vue'
import { createRouter, createMemoryHistory } from 'vue-router'
import { defineComponent } from 'vue'
import { createI18n } from 'vue-i18n'
import base from '@/i18n/locales/en.json'
import tagLists from '@/i18n/locales/tag-lists.en.json'
config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en: { ...base, tagLists } } })]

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
  cover_remix_id: null,
  visibility: 'public',
  default_visibility: null,
  default_license: null,
  backend_name: null,
  git_remote: null,
}

const BETA_SPACE = { ...ALPHA_SPACE, slug: 'beta', name: 'Beta' }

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
      { path: '/s/:space/:view/:key', component: SpaceView },
      { path: '/home', component: Stub },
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
        CustomizePanel: true,
        PortalSurface: true,
        MembersSurface: true,
        InvitationsSurface: true,
        SpaceMediaTagsSurface: true,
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

  it('gates the Members tab behind canManage — a non-manager sees the access notice, not the surface', async () => {
    // Default perm role is 'editor' (a writer, not a manager) and isAdmin=false.
    const wrapper = await mountView('/s/alpha/members')
    expect(wrapper.find('members-surface-stub').exists()).toBe(false)
    expect(wrapper.text()).toContain('You need space admin access to manage members')
  })

  it('renders MembersSurface for a space-admin', async () => {
    vi.mocked(getMySpacePermission).mockResolvedValue(
      { ...ALPHA_PERM, role: 'space-admin' } as never,
    )
    const wrapper = await mountView('/s/alpha/members')
    expect(wrapper.find('members-surface-stub').exists()).toBe(true)
    expect(wrapper.text()).not.toContain('You need space admin access')
  })

  it('renders MembersSurface for a system admin even without a space role', async () => {
    isAdminRef.value = true
    vi.mocked(getMySpacePermission).mockResolvedValue(
      { ...ALPHA_PERM, role: 'reader', can_write: false } as never,
    )
    const wrapper = await mountView('/s/alpha/members')
    expect(wrapper.find('members-surface-stub').exists()).toBe(true)
  })

  it('gates Media tags behind canManage — a non-manager sees the access notice, not the surface', async () => {
    const wrapper = await mountView('/s/alpha/media-tags')
    expect(wrapper.find('space-media-tags-surface-stub').exists()).toBe(false)
    expect(wrapper.text()).toContain('Only space administrators can manage media tags.')
  })

  it('renders the Media tags surface for a space-admin, with the list the address names', async () => {
    vi.mocked(getMySpacePermission).mockResolvedValue({ ...ALPHA_PERM, role: 'space-admin' } as never)
    const lists = await mountView('/s/alpha/media-tags')
    expect(lists.find('space-media-tags-surface-stub').attributes('listkey')).toBeUndefined()
    const editor = await mountView('/s/alpha/media-tags/3')
    expect(editor.find('space-media-tags-surface-stub').attributes('listkey')).toBe('3')
  })

  it('shows not-found state and a link to /home when space is missing', async () => {
    vi.mocked(listSpaces).mockResolvedValue([] as never)
    const wrapper = await mountView('/s/ghost/overview')
    // No panel stub should be present
    expect(wrapper.find('overview-panel-stub').exists()).toBe(false)
    expect(wrapper.find('posts-panel-stub').exists()).toBe(false)
    // The not-found copy should be visible
    expect(wrapper.text()).toContain('Space not found')
    // RouterLink to /home must exist
    const link = wrapper.find('a[href="/home"]')
    expect(link.exists()).toBe(true)
  })

  it('remounts the active panel on a space change so its mount-time fetch re-runs', async () => {
    let mediaMounts = 0
    const MediaSpy = defineComponent({
      setup() { onMounted(() => { mediaMounts++ }); return () => h('div', 'media') },
    })
    vi.mocked(listSpaces).mockResolvedValue([ALPHA_SPACE, BETA_SPACE] as never)

    const router = makeRouter('/s/alpha/media')
    await router.isReady()
    mount(SpaceView, {
      global: {
        plugins: [router],
        stubs: { OverviewPanel: true, PostsPanel: true, MediaPanel: MediaSpy, WritePanel: true, SettingsPanel: true },
      },
    })
    await flushPromises()
    expect(mediaMounts).toBe(1)

    await router.push('/s/beta/media')
    await flushPromises()
    // :key="space.slug" forces a clean remount, so the panel reloads space B's
    // data instead of showing space A's (no per-panel watch needed).
    expect(mediaMounts).toBe(2)
  })
})

describe('Customize permission integration', () => {
  it('shows a locked editor to space admins and refreshes on a forbidden save', async () => {
    vi.mocked(getMySpacePermission).mockResolvedValueOnce({ ...ALPHA_PERM, role: 'space-admin', can_customize: true } as never)
    const wrapper = await mountView('/s/alpha/customize')
    const panel = wrapper.getComponent({ name: 'CustomizePanel' })
    expect(panel.props('canCustomize')).toBe(true)
    vi.mocked(getMySpacePermission).mockResolvedValueOnce({ ...ALPHA_PERM, role: 'space-admin', can_customize: false } as never)
    panel.vm.$emit('permission-denied')
    await flushPromises()
    expect(getMySpacePermission).toHaveBeenCalledTimes(2)
    expect(panel.props('canCustomize')).toBe(false)
  })
  it('never turns an ordinary editor into a customizer', async () => {
    const wrapper = await mountView('/s/alpha/customize')
    expect(wrapper.findComponent({ name: 'CustomizePanel' }).exists()).toBe(false)
  })
  it('waits for the server capability even for a system admin', async () => {
    isAdminRef.value = true
    const wrapper = await mountView('/s/alpha/customize')
    expect(wrapper.getComponent({ name: 'CustomizePanel' }).props('canCustomize')).toBe(false)
  })
})

it('keeps a denied editor mounted and locked if permission refresh fails', async () => {
  vi.mocked(getMySpacePermission).mockResolvedValueOnce({ ...ALPHA_PERM, role: 'space-admin', can_customize: true } as never)
  const wrapper = await mountView('/s/alpha/customize')
  const panel = wrapper.getComponent({ name: 'CustomizePanel' })
  vi.mocked(getMySpacePermission).mockRejectedValueOnce(new Error('Offline'))
  panel.vm.$emit('permission-denied')
  await flushPromises()
  expect(wrapper.getComponent({ name: 'CustomizePanel' }).vm).toBe(panel.vm)
  expect(panel.props('canCustomize')).toBe(false)
})
