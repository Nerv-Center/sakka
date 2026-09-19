import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest'
import { mount, flushPromises, enableAutoUnmount, config } from '@vue/test-utils'
import { ref } from 'vue'
import { createRouter, createMemoryHistory } from 'vue-router'
import { defineComponent } from 'vue'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]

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
  getMySpacePermission: vi.fn(),
}))

import HybridShell from './HybridShell.vue'
import hybridShellSource from './HybridShell.vue?raw'
import { listSpaces, getMySpacePermission } from '@/api/client'

enableAutoUnmount(afterEach)

// Minimal SpaceInfo-compatible stubs (only the fields the shell reads).
const SPACES = [
  {
    slug: 'alpha', name: 'Alpha', space_type: 'wiki', description: '',
    theme: null, layout: null, cover: null,
    cover_remix_id: null, visibility: 'public', default_visibility: null,
    default_license: null, backend_name: null, git_remote: null,
  },
  {
    slug: 'beta', name: 'Beta', space_type: 'blog', description: '',
    theme: null, layout: null, cover: null,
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
      // Space routes — no atom; resolveNav uses the /s/ pattern.
      { path: '/s/:space/:view',  component: Stub },
      { path: '/s/:space',        component: Stub },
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
  vi.mocked(getMySpacePermission).mockResolvedValue({ role: 'space-admin', can_write: true } as never)
})

describe('HybridShell', () => {
  it('turns the fixed subnav into a horizontal strip on narrow viewports', () => {
    expect(hybridShellSource).toMatch(/@media \(max-width: 760px\)[\s\S]*\.kanri-body\s*\{[^}]*flex-direction:\s*column/)
    expect(hybridShellSource).toMatch(/@media \(max-width: 760px\)[\s\S]*\.kanri-subnav\s*\{[^}]*overflow-x:\s*auto/)
    expect(hybridShellSource).toMatch(/@media \(max-width: 760px\)[\s\S]*\.kanri-subnav-item\s*\{[^}]*flex:\s*0 0 auto/)
  })

  it('keeps the compact narrow-screen launcher button accessible by name', async () => {
    const wrapper = await mountShell('/admin/dashboard')
    expect(wrapper.get('[data-testid="kanri-jump"]').attributes('aria-label')).toBe('Jump to anything')
  })

  it('renders the scope rail with the real spaces', async () => {
    const wrapper = await mountShell('/admin/dashboard')
    expect(wrapper.find('[data-testid="kanri-rail-house"]').exists()).toBe(true)
    expect(wrapper.find('[data-testid="kanri-rail-space-alpha"]').exists()).toBe(true)
    expect(wrapper.find('[data-testid="kanri-rail-space-beta"]').exists()).toBe(true)
  })

  it('on an admin route, shows the Admin tab and the active view in the sub-nav', async () => {
    const wrapper = await mountShell('/admin/themes')
    expect(wrapper.find('[data-testid="kanri-tab-admin"]').exists()).toBe(true)
    expect(wrapper.find('[data-testid="kanri-tab-manage"]').exists()).toBe(true)
    expect(wrapper.find('[data-testid="kanri-view-themes"]').classes()).toContain('on')
  })

  it('shows no house tabs for a non-admin (the house console is admin-only)', async () => {
    // Every house domain's views live under /admin/* (admin-only), so a
    // non-admin gets no house tabs — their house is the /home surface + rail.
    user.value = { role: 'author', username: 'tester', display_name: null }
    const wrapper = await mountShell('/admin/posts')
    expect(wrapper.find('[data-testid="kanri-tab-admin"]').exists()).toBe(false)
    expect(wrapper.find('[data-testid="kanri-tab-manage"]').exists()).toBe(false)
  })

  it('opens the ⌘K launcher', async () => {
    const wrapper = await mountShell('/admin/dashboard')
    expect(wrapper.find('[data-testid="kanri-launcher-input"]').exists()).toBe(false)
    await wrapper.find('[data-testid="kanri-jump"]').trigger('click')
    expect(wrapper.find('[data-testid="kanri-launcher-input"]').exists()).toBe(true)
  })

  it('⌘K launcher lists house views for an admin', async () => {
    const wrapper = await mountShell('/admin/dashboard')
    await wrapper.find('[data-testid="kanri-jump"]').trigger('click')
    await wrapper.vm.$nextTick()
    const text = wrapper.find('.kanri-launcher-list').text()
    expect(text).toContain('Themes')
    expect(text).toContain('Firewall')
  })

  it('⌘K launcher: space tab view paths are resolved (no sentinel "" paths push)', async () => {
    // Mount on a space route so deriveShell enters the space branch.
    // The user is site-admin (role: 'admin') so all three domains are visible.
    // getMySpacePermission returns space-admin so the space branch is fully open.
    const wrapper = await mountShell('/s/alpha/overview')
    await flushPromises()

    // Open the launcher.
    await wrapper.find('[data-testid="kanri-jump"]').trigger('click')
    await wrapper.vm.$nextTick()

    // Collect all rendered launcher rows (house-kind: the views from shell.tabs).
    const rows = wrapper.findAll('.kanri-launcher-row')
    expect(rows.length).toBeGreaterThan(0)

    // Spy on the router's push so we can capture what each row calls.
    const pushCalls: string[] = []
    const router = wrapper.vm.$router as any
    const originalPush = router.push.bind(router)
    router.push = vi.fn((path: string) => { pushCalls.push(path); return originalPush(path) })

    // Click every house-kind row (all rows before the space-separator entries
    // are view rows; we simply click ALL rows and check none push '').
    for (const row of rows) {
      pushCalls.length = 0
      await row.trigger('click')
      // If the row fired router.push, the path must be non-empty.
      if (pushCalls.length > 0) {
        expect(pushCalls[0]).not.toBe('')
        expect(pushCalls[0]).toBeTruthy()
      }
    }
  })

  it('account page (admin): launcher still offers house views', async () => {
    // /profile is the account level — no domain tabs — but the launcher must
    // still let an admin jump to a house view (regression: tabs=[] left the
    // launcher with only spaces).
    const wrapper = await mountShell('/profile', 'profile')
    await wrapper.find('[data-testid="kanri-jump"]').trigger('click')
    await wrapper.vm.$nextTick()
    const text = wrapper.find('.kanri-launcher-list').text()
    expect(text).toContain('Themes') // an admin-only house view, reachable from /profile
  })

  it('account page (non-admin): launcher offers Home, not admin-only views', async () => {
    // A non-admin's house views are all admin-gated, so the account launcher
    // offers a single Home entry to /home instead of dead /admin/* links.
    user.value = { role: 'author', username: 'tester', display_name: null }
    const wrapper = await mountShell('/profile', 'profile')
    await wrapper.find('[data-testid="kanri-jump"]').trigger('click')
    await wrapper.vm.$nextTick()
    const text = wrapper.find('.kanri-launcher-list').text()
    expect(text).toContain('Home')
    expect(text).not.toContain('Themes')
  })

  it('on a space route, a system admin with no per-space role shows the "instance admin" chip (not "site admin")', async () => {
    // Admin user, but no explicit per-space permission row → the fallback chip.
    vi.mocked(getMySpacePermission).mockResolvedValue({ role: null, can_write: true } as never)
    user.value = { role: 'admin', username: 'tester', display_name: null }
    const wrapper = await mountShell('/s/alpha/overview')
    const chip = wrapper.find('[data-testid="kanri-role-chip"]')
    expect(chip.exists()).toBe(true)
    expect(chip.text()).toBe('instance admin')
  })
})
