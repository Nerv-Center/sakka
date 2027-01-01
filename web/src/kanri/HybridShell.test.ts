vi.mock('@/composables/useOperator', () => ({ useOperator: () => ({ isOperator: { value: true }, refreshOperator: async () => {} }) }))
import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest'
import { mount, flushPromises, enableAutoUnmount, config } from '@vue/test-utils'
import { ref } from 'vue'
import { createRouter, createMemoryHistory } from 'vue-router'
import { defineComponent } from 'vue'
import { createI18n } from 'vue-i18n'
import base from '@/i18n/locales/en.json'
import investigations from '@/i18n/locales/investigations.en.json'
import tagLists from '@/i18n/locales/tag-lists.en.json'
const en = { ...base, investigations, tagLists }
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

const modalOpen = vi.hoisted(() => ({ value: false }))
vi.mock('@/utils/modal-dialog', () => ({ isModalDialogOpen: () => modalOpen.value }))

const setMode = vi.fn()
vi.mock('@/composables/useAdminTheme', () => ({
  useAdminTheme: () => ({ mode: ref('dark'), resolvedMode: ref('dark'), setMode }),
}))

vi.mock('@/api/client', () => ({
  listSpaces: vi.fn(),
  getMySpacePermission: vi.fn(),
}))

const otherUser = await vi.hoisted(async () => {
  const { ref } = await import('vue')
  return { windowClosed: ref(false), signedInNow: ref('unknown'), signIn: vi.fn(), readOnly: ref(false) }
})
vi.mock('@/composables/useOtherUser', () => ({ useOtherUser: () => otherUser, usePageReadOnly: () => otherUser.readOnly }))

import HybridShell from './HybridShell.vue'
import ShellMenuDrawer from './ShellMenuDrawer.vue'
import { listSpaces, getMySpacePermission } from '@/api/client'

enableAutoUnmount(afterEach)

// Minimal SpaceInfo-compatible stubs (only the fields the shell reads).
const SPACES = [
  {
    slug: 'alpha', name: 'Alpha', space_type: 'wiki', description: '',
    theme: null, layout: null, cover: null,
    cover_remix_id: null, visibility: 'public' as const, default_visibility: null,
    default_license: null, backend_name: null, git_remote: null,
  },
  {
    slug: 'beta', name: 'Beta', space_type: 'blog', description: '',
    theme: null, layout: null, cover: null,
    cover_remix_id: null, visibility: 'public' as const, default_visibility: null,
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
      { path: '/admin/spaces', component: Stub, meta: { atom: 'spaces' } },
      { path: '/admin/dashboard', component: Stub, meta: { atom: 'dashboard' } },
      { path: '/admin/themes',    component: Stub, meta: { atom: 'themes' } },
      { path: '/admin/posts',     component: Stub, meta: { atom: 'posts' } },
      { path: '/admin/settings/general', component: Stub, meta: { atom: 'settings' } },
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
  modalOpen.value = false
  vi.clearAllMocks()
  user.value = { role: 'admin', username: 'tester', display_name: null }
  vi.mocked(listSpaces).mockResolvedValue(SPACES as never)
  vi.mocked(getMySpacePermission).mockResolvedValue({ role: 'space-admin', can_write: true } as never)
})

describe('Large space inventory', () => {
  it('keeps the current space in a bounded rail and reaches all spaces through search', async () => {
    vi.mocked(listSpaces).mockResolvedValue(Array.from({ length: 301 }, (_, i) => ({ ...SPACES[0]!, category_count: 0, slug: `circle-${i}`, name: `Circle ${i}` })))
    const wrapper = await mountShell('/s/circle-300/overview')
    expect(wrapper.findAll('[data-testid^="kanri-rail-space-"]')).toHaveLength(4)
    expect(wrapper.get('[data-testid="kanri-rail-space-circle-300"]').classes()).toContain('on')
    await wrapper.get('[data-testid="kanri-rail-spaces"]').trigger('click')
    expect(wrapper.findAll('[role="option"]')).toHaveLength(30)
    for (let n = 0; n < 10; n++) await wrapper.get('button[aria-label="Next page"]').trigger('click')
    expect(wrapper.findAll('[role="option"]')).toHaveLength(1)
    expect(wrapper.get('[role="option"]').text()).toContain('Circle 300')
    expect(wrapper.get('button[aria-label="Next page"]').attributes('disabled')).toBeDefined()
    await wrapper.get('input[aria-label="Search spaces…"]').setValue('circle-299')
    expect(wrapper.findAll('[role="option"]')).toHaveLength(1)
    await wrapper.get('input[aria-label="Search spaces…"]').trigger('keydown', { key: 'Enter' })
    await flushPromises()
    expect(wrapper.vm.$route.path).toBe('/s/circle-299/overview')
    expect(wrapper.find('[data-testid="kanri-space-picker"]').exists()).toBe(false)
    expect(wrapper.get('[data-testid="kanri-rail-space-circle-299"]').classes()).toContain('on')
    expect(wrapper.findAll('[data-testid^="kanri-rail-space-"]').map(row => row.attributes('data-testid'))).toEqual(['kanri-rail-space-circle-0', 'kanri-rail-space-circle-1', 'kanri-rail-space-circle-10', 'kanri-rail-space-circle-299'])
  }, process.env.CI_PIPELINE_EVENT ? 15_000 : undefined)

  it('reports failed space loading and retries without admin actions for readers', async () => {
    user.value = { role: 'author', username: 'tester', display_name: null }
    vi.mocked(listSpaces).mockRejectedValueOnce(new Error('offline')).mockResolvedValueOnce(SPACES as never)
    const wrapper = await mountShell('/s/alpha/overview')
    await wrapper.get('[data-testid="kanri-rail-spaces"]').trigger('click')
    expect(wrapper.text()).toContain('Could not load spaces')
    expect(wrapper.find('[data-testid="picker-new-space"]').exists()).toBe(false)
    await wrapper.get('[data-testid="picker-retry"]').trigger('click')
    await flushPromises()
    expect(wrapper.findAll('[role="option"]')).toHaveLength(2)
  })
})

describe('While another user is signed in', () => {
  afterEach(() => { otherUser.windowClosed.value = otherUser.readOnly.value = false })

  it('the head offers the sign-in once the window is closed, and the page can be read but not changed', async () => {
    const wrapper = await mountShell('/admin/dashboard')
    const status = () => wrapper.find('[data-testid="other-user-status"]')
    const page = wrapper.get('.kanri-surface > fieldset')
    expect(status().exists()).toBe(false)
    expect(page.attributes('disabled')).toBeUndefined()
    otherUser.windowClosed.value = otherUser.readOnly.value = true
    await flushPromises()
    expect(status().exists()).toBe(true)
    expect(page.attributes('disabled')).toBeDefined()
    expect(wrapper.find('fieldset .kanri-tabs, fieldset [data-testid="kanri-jump"]').exists()).toBe(false)
    await status().get('button').trigger('click')
    expect(otherUser.signIn).toHaveBeenCalledOnce()
  })
})

describe('HybridShell', () => {
  it('retains named navigation groups for Settings', async () => {
    const wrapper = await mountShell('/admin/settings/general', 'settings')
    const groups = wrapper.get('[aria-label="Section navigation"]').findAll('[role="group"]')
    expect(groups.map(group => group.attributes('aria-label'))).toEqual(['Configuration', 'Access', 'Security', 'Operations'])
    expect(wrapper.findAll('.kanri-subnav-sec').map(heading => heading.text())).toEqual(['Configuration', 'Access', 'Security', 'Operations'])
  })

  it('keeps the compact narrow-screen launcher button accessible by name', async () => {
    const wrapper = await mountShell('/admin/dashboard')
    expect(wrapper.get('[data-testid="kanri-jump"]').attributes('aria-label')).toBe('Search…')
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

  it('highlights only the gear on a Settings page', async () => {
    const wrapper = await mountShell('/admin/settings/general', 'settings')
    expect(wrapper.get('[data-testid="kanri-rail-settings"]').classes()).toContain('on')
    expect(wrapper.get('[data-testid="kanri-rail-house"]').classes()).not.toContain('on')
  })

  it('highlights only the mark on a Manage page', async () => {
    const wrapper = await mountShell('/admin/posts', 'posts')
    expect(wrapper.get('[data-testid="kanri-rail-house"]').classes()).toContain('on')
    expect(wrapper.get('[data-testid="kanri-rail-settings"]').classes()).not.toContain('on')
  })

  it('highlights only the mark on the Addons page, listed under Customize after Snippets', async () => {
    const wrapper = await mountShell('/admin/addons', 'addons')
    expect(wrapper.get('[data-testid="kanri-rail-house"]').classes()).toContain('on')
    expect(wrapper.get('[data-testid="kanri-rail-settings"]').classes()).not.toContain('on')
    expect(wrapper.get('[data-testid="kanri-tab-customize"]').classes()).toContain('on')
    const views = wrapper.findAll('[data-testid^="kanri-view-"]').map(v => v.attributes('data-testid'))
    expect(views.indexOf('kanri-view-addons')).toBe(views.indexOf('kanri-view-snippets') + 1)
    expect(views.indexOf('kanri-view-snippets')).toBeGreaterThan(-1)
  })

  it('highlights one space tile on a space page and neither mark nor gear', async () => {
    const wrapper = await mountShell('/s/beta/overview')
    const on = wrapper.findAll('.kanri-rail .on').map(el => el.attributes('data-testid'))
    expect(on).toEqual(['kanri-rail-space-beta'])
  })

  it('highlights only the account button on an account page', async () => {
    const wrapper = await mountShell('/profile', 'profile')
    const on = wrapper.findAll('.kanri-rail .on').map(el => el.attributes('data-testid'))
    expect(on).toEqual(['kanri-rail-account'])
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
    const pushCalls: Parameters<typeof router.push>[0][] = []
    const router = wrapper.vm.$router
    const originalPush = router.push.bind(router)
    router.push = vi.fn((path: Parameters<typeof router.push>[0]) => { pushCalls.push(path); return originalPush(path) })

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

  it('on a space route, a system admin with no per-space role shows the "Instance admin" chip (not "site admin")', async () => {
    // Admin user, but no explicit per-space permission row → the fallback chip.
    vi.mocked(getMySpacePermission).mockResolvedValue({ role: null, can_write: true } as never)
    user.value = { role: 'admin', username: 'tester', display_name: null }
    const wrapper = await mountShell('/s/alpha/overview')
    const chip = wrapper.find('[data-testid="kanri-role-chip"]')
    expect(chip.exists()).toBe(true)
    expect(chip.text()).toBe('Instance admin')
  })

  it('on a space route, names the per-space role on the chip', async () => {
    vi.mocked(getMySpacePermission).mockResolvedValue({ role: 'space-admin', can_write: true } as never)
    const wrapper = await mountShell('/s/alpha/overview')
    expect(wrapper.get('[data-testid="kanri-role-chip"]').text()).toBe('Space admin')
  })
})

describe('scoped settings shell', () => {
  it('does not repeat a single group title beside the same navigation choices', async () => {
    const wrapper = await mountShell('/admin/settings/appearance', 'settings')
    expect(wrapper.get('[aria-label="Section navigation"]').text().match(/Appearance/g)).toHaveLength(1)
    expect(wrapper.get('[data-testid="kanri-view-appearance"]').attributes('aria-current')).toBe('page')
  })

  it('uses one search control across Customize and Settings', async () => {
    for (const path of ['/admin/themes', '/admin/settings/security']) {
      const wrapper = await mountShell(path, 'settings')
      expect(wrapper.find('[data-testid="settings-search-input"]').exists()).toBe(false)
      expect(wrapper.findAll('[data-testid="kanri-jump"]')).toHaveLength(1)
      expect(wrapper.findAll('.kanri-subnav')).toHaveLength(1)
      expect(wrapper.findAll('.kanri-tab').map(tab => tab.text())).toEqual(['Manage', 'Customize', 'Settings'])
      wrapper.unmount()
    }
  })
  it('labels the instance settings shortcut explicitly and hides it from non-admins', async () => {
    const admin = await mountShell('/s/alpha/posts')
    expect(admin.get('[data-testid="kanri-rail-settings"]').attributes('title')).toBe('Instance settings')
    admin.unmount()
    user.value.role = 'user'
    const member = await mountShell('/s/alpha/posts')
    expect(member.find('[data-testid="kanri-rail-settings"]').exists()).toBe(false)
  })
})


describe('unified shell search', () => {
  it('finds a setting from Manage and opens its exact field', async () => {
    const wrapper = await mountShell('/admin/dashboard')
    await wrapper.get('[data-testid="kanri-jump"]').trigger('click')
    await wrapper.get('[data-testid="kanri-launcher-input"]').setValue('base url')
    const result = wrapper.get('.kanri-launcher-row')
    expect(result.text()).toContain('Base URL')
    expect(result.text()).toContain('Instance › Settings › General')
    const push = vi.spyOn(wrapper.vm.$router, 'push')
    await result.trigger('click')
    expect(push).toHaveBeenCalledWith('/admin/settings/general#base_url')
    expect(wrapper.find('[data-testid="kanri-launcher-input"]').exists()).toBe(false)
  })

  it('keeps pages and spaces in the same live results', async () => {
    const wrapper = await mountShell('/admin/dashboard')
    await wrapper.get('[data-testid="kanri-jump"]').trigger('click')
    const input = wrapper.get('[data-testid="kanri-launcher-input"]')
    await input.setValue('firewall')
    expect(wrapper.get('.kanri-launcher-list').text()).toContain('Firewall')
    await input.setValue('beta')
    const result = wrapper.get('.kanri-launcher-row')
    expect(result.text()).toContain('Beta')
    const push = vi.spyOn(wrapper.vm.$router, 'push')
    await result.trigger('click')
    expect(push).toHaveBeenCalledWith('/s/beta/overview')
  })

  it('ranks the current space and area first while retaining instance results', async () => {
    const wrapper = await mountShell('/s/alpha/customize')
    await wrapper.get('[data-testid="kanri-jump"]').trigger('click')
    const input = wrapper.get('[data-testid="kanri-launcher-input"]')
    await input.setValue('theme')
    expect(wrapper.findAll('.kanri-launcher-row')[0]!.text()).toContain('Alpha › Customize')
    expect(wrapper.get('.kanri-launcher-list').text()).toContain('Instance › Customize')
    await input.setValue('base url')
    expect(wrapper.get('.kanri-launcher-list').text()).toContain('Base URL')
  })

  it('keeps locked space settings findable without exposing instance settings to a space admin', async () => {
    user.value.role = 'user'
    vi.mocked(getMySpacePermission).mockResolvedValue({ role: 'space-admin', can_write: true, can_customize: false } as never)
    const wrapper = await mountShell('/s/alpha/customize')
    await wrapper.get('[data-testid="kanri-jump"]').trigger('click')
    const input = wrapper.get('[data-testid="kanri-launcher-input"]')
    await input.setValue('theme')
    expect(wrapper.get('.kanri-launcher-list').text()).toContain('Theme')
    expect(wrapper.get('.kanri-launcher-list').text()).not.toContain('Instance')
    await input.setValue('base url')
    expect(wrapper.findAll('.kanri-launcher-row')).toHaveLength(0)
  })

  it('does not offer restricted fields to a space reader', async () => {
    user.value.role = 'user'
    vi.mocked(getMySpacePermission).mockResolvedValue({ role: 'reader', can_write: false, can_customize: false } as never)
    const wrapper = await mountShell('/s/alpha/overview')
    await wrapper.get('[data-testid="kanri-jump"]').trigger('click')
    await wrapper.get('[data-testid="kanri-launcher-input"]').setValue('theme')
    expect(wrapper.findAll('.kanri-launcher-row')).toHaveLength(0)
  })

  it('opens the same palette with slash while leaving editable controls alone', async () => {
    const wrapper = await mountShell('/admin/dashboard')
    for (const element of [document.createElement('input'), document.createElement('textarea'), document.createElement('select'), document.createElement('div')]) {
      if (element.tagName === 'DIV') element.setAttribute('contenteditable', '')
      document.body.append(element)
      element.dispatchEvent(new KeyboardEvent('keydown', { key: '/', bubbles: true, cancelable: true }))
      await wrapper.vm.$nextTick()
      expect(wrapper.find('[data-testid="kanri-launcher-input"]').exists()).toBe(false)
      element.remove()
    }
    window.dispatchEvent(new KeyboardEvent('keydown', { key: '/', cancelable: true }))
    await flushPromises()
    expect(wrapper.find('[data-testid="kanri-launcher-input"]').exists()).toBe(true)
  })

  it('opens nothing from slash or Ctrl+K behind an open modal dialog', async () => {
    const wrapper = await mountShell('/admin/dashboard')
    modalOpen.value = true
    for (const init of [{ key: '/' }, { key: 'k', ctrlKey: true }]) {
      window.dispatchEvent(new KeyboardEvent('keydown', { ...init, cancelable: true }))
      await flushPromises()
      expect(wrapper.find('[data-testid="kanri-launcher-input"]').exists()).toBe(false)
    }
  })

  it('closes its own open launcher with Ctrl+K', async () => {
    const wrapper = await mountShell('/admin/dashboard')
    await wrapper.get('[data-testid="kanri-jump"]').trigger('click')
    // The launcher is itself a modal dialog.
    modalOpen.value = true
    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'k', ctrlKey: true, cancelable: true }))
    await flushPromises()
    expect(wrapper.find('[data-testid="kanri-launcher-input"]').exists()).toBe(false)
  })

  it('supports arrow selection and Enter, and resets selection when the query changes', async () => {
    const wrapper = await mountShell('/admin/dashboard')
    await wrapper.get('[data-testid="kanri-jump"]').trigger('click')
    const input = wrapper.get('[data-testid="kanri-launcher-input"]')
    await input.setValue('theme')
    await input.trigger('keydown', { key: 'ArrowDown' })
    expect(wrapper.findAll('[aria-selected="true"]')).toHaveLength(1)
    await input.setValue('base url')
    expect(wrapper.get('[aria-selected="true"]').text()).toContain('Base URL')
    const push = vi.spyOn(wrapper.vm.$router, 'push')
    await input.trigger('keydown', { key: 'Enter' })
    expect(push).toHaveBeenCalledWith('/admin/settings/general#base_url')
  })
})

describe('space creation rail shortcut', () => {
  it('opens the existing creation form from any scope', async () => {
    const wrapper = await mountShell('/s/alpha/overview')
    const push = vi.spyOn(wrapper.vm.$router, 'push')
    await wrapper.get('[data-testid="kanri-rail-new"]').trigger('click')
    expect(push).toHaveBeenCalledWith({ path: '/admin/spaces', query: { create: 'space' } })
  })
  it('does not offer instance-only creation to a space admin', async () => {
    user.value.role = 'user'
    const wrapper = await mountShell('/s/alpha/overview')
    expect(wrapper.find('[data-testid="kanri-rail-new"]').exists()).toBe(false)
  })
})

describe('phone menu', () => {
  const realMatchMedia = window.matchMedia
  type Query = { matches: boolean; media: string; listeners: Set<() => void> }
  let queries: Query[] = []
  /** Mock the media queries; calling it again switches the width and notifies listeners. */
  function setWidth(phone: boolean) {
    for (const q of queries) { q.matches = phone && q.media.includes('max-width: 600px'); q.listeners.forEach(fn => fn()) }
    window.matchMedia = ((query: string) => {
      const q: Query = { matches: phone && query.includes('max-width: 600px'), media: query, listeners: new Set() }
      queries.push(q)
      return {
        get matches() { return q.matches }, media: query,
        addEventListener: (_: string, fn: () => void) => q.listeners.add(fn),
        removeEventListener: (_: string, fn: () => void) => q.listeners.delete(fn),
        addListener() {}, removeListener() {}, onchange: null, dispatchEvent: () => false,
      }
    }) as unknown as typeof window.matchMedia
  }
  beforeEach(() => { queries = [] })
  afterEach(() => { window.matchMedia = realMatchMedia })
  /** Press the menu button and wait for the drawer, which loads on first use. */
  async function openMenu(wrapper: Awaited<ReturnType<typeof mountShell>>) {
    await wrapper.get('[data-testid="kanri-menu-button"]').trigger('click')
    await flushPromises()
  }

  it('loads the drawer only when the menu opens', async () => {
    setWidth(true)
    const wrapper = await mountShell('/admin/dashboard')
    expect(wrapper.findComponent(ShellMenuDrawer).exists()).toBe(false)
    await openMenu(wrapper)
    // An async wrapper keeps the drawer out of the app's entry chunk.
    const lazy = wrapper.findComponent({ name: 'AsyncComponentWrapper' })
    expect(lazy.exists()).toBe(true)
    expect(lazy.findComponent(ShellMenuDrawer).exists()).toBe(true)
  })

  it('shows the message about another user in place of the title on a phone, and next to it on a desktop', async () => {
    const wrapper = await mountShell('/admin/dashboard')
    try {
      otherUser.windowClosed.value = true
      await flushPromises()
      expect(wrapper.find('.kanri-ctx').exists()).toBe(true)
      wrapper.unmount()
      setWidth(true)
      const phone = await mountShell('/admin/dashboard')
      expect(phone.find('[data-testid="other-user-status"]').exists()).toBe(true)
      expect(phone.find('.kanri-ctx').exists()).toBe(false)
    } finally { otherUser.windowClosed.value = false }
  })

  it('replaces the rail, area tabs and view strip with a menu button on a phone', async () => {
    setWidth(true)
    const wrapper = await mountShell('/s/alpha/overview')
    expect(wrapper.find('.kanri-rail').exists()).toBe(false)
    expect(wrapper.find('.kanri-tabs').exists()).toBe(false)
    expect(wrapper.find('.kanri-subnav').exists()).toBe(false)
    const button = wrapper.get('[data-testid="kanri-menu-button"]')
    expect(button.attributes('aria-label')).toBe('Menu')
    expect(button.attributes('aria-expanded')).toBe('false')
    expect(wrapper.find('.kanri-kind').exists()).toBe(false)
    expect(wrapper.get('[data-testid="kanri-jump"]').attributes('aria-label')).toBeTruthy()
  })

  it('keeps the rail, tabs and view strip, and has no menu button, above 600 px', async () => {
    setWidth(false)
    const wrapper = await mountShell('/s/alpha/overview')
    expect(wrapper.find('[data-testid="kanri-menu-button"]').exists()).toBe(false)
    expect(wrapper.find('.kanri-rail').exists()).toBe(true)
    expect(wrapper.find('.kanri-tabs').exists()).toBe(true)
    expect(wrapper.find('.kanri-subnav').exists()).toBe(true)
  })

  it('opens the menu, goes to the chosen view and unmounts the drawer', async () => {
    setWidth(true)
    const wrapper = await mountShell('/admin/dashboard')
    await openMenu(wrapper)
    expect(wrapper.get('[data-testid="kanri-menu-button"]').attributes('aria-expanded')).toBe('true')
    expect(wrapper.find('dialog[aria-label="Menu"]').exists()).toBe(true)
    await wrapper.get('[data-testid="kanri-menu-view-themes"]').trigger('click')
    await flushPromises()
    expect(wrapper.vm.$route.path).toBe('/admin/themes')
    expect(wrapper.find('dialog[aria-label="Menu"]').exists()).toBe(false)
  })

  it('closes the open menu when the window grows past a phone, without a missing button to focus', async () => {
    setWidth(true)
    const wrapper = await mountShell('/s/alpha/overview')
    await openMenu(wrapper)
    expect(wrapper.find('dialog[aria-label="Menu"]').exists()).toBe(true)
    setWidth(false)
    await flushPromises()
    expect(wrapper.find('dialog[aria-label="Menu"]').exists()).toBe(false)
    expect(wrapper.find('[data-testid="kanri-menu-button"]').exists()).toBe(false)
    expect(wrapper.find('.kanri-rail').exists()).toBe(true)
  })

  it('keeps the full scope name in a title and on one line on a phone', async () => {
    setWidth(true)
    vi.mocked(listSpaces).mockResolvedValue([{ ...SPACES[0]!, name: 'A very long space name that cannot fit the top bar of a phone' }] as never)
    const wrapper = await mountShell('/s/alpha/overview')
    const title = wrapper.get('.kanri-ctx-title')
    expect(title.attributes('title')).toBe('A very long space name that cannot fit the top bar of a phone')
    expect(title.classes()).toContain('kanri-ctx-title--phone')
  })

  it('shows the space type label in the menu', async () => {
    setWidth(true)
    const wrapper = await mountShell('/s/alpha/overview')
    await openMenu(wrapper)
    expect(wrapper.get('[data-testid="kanri-menu-scope"]').text()).toContain('Wiki')
    expect(wrapper.get('[data-testid="kanri-menu-scope"]').text()).not.toContain('wiki')
  })

  it('lists only the views the space reader sees', async () => {
    setWidth(true)
    user.value = { role: 'user', username: 'tester', display_name: null }
    vi.mocked(getMySpacePermission).mockResolvedValue({ role: 'reader', can_write: false } as never)
    const wrapper = await mountShell('/s/alpha/overview')
    await openMenu(wrapper)
    expect(wrapper.find('[data-testid="kanri-menu-view-overview"]').exists()).toBe(true)
    expect(wrapper.find('[data-testid="kanri-menu-section-customize"]').exists()).toBe(false)
    expect(wrapper.find('[data-testid="kanri-menu-view-pages"]').exists()).toBe(false)
    expect(wrapper.find('[data-testid="kanri-menu-view-write"]').exists()).toBe(false)
    expect(wrapper.find('[data-testid="kanri-menu-settings"]').exists()).toBe(false)
  })

  it('switches the theme from the menu and keeps the menu open', async () => {
    setWidth(true)
    const wrapper = await mountShell('/admin/dashboard')
    await openMenu(wrapper)
    await wrapper.get('[data-testid="kanri-menu-theme"]').trigger('click')
    await flushPromises()
    // The mocked theme is dark; the next mode in the cycle is auto.
    expect(setMode).toHaveBeenCalledWith('auto')
    expect(wrapper.find('dialog[aria-label="Menu"]').exists()).toBe(true)
  })

  it('opens the Spaces list from the scope row and closes the menu', async () => {
    setWidth(true)
    const wrapper = await mountShell('/s/alpha/overview')
    await openMenu(wrapper)
    await wrapper.get('[data-testid="kanri-menu-scope"]').trigger('click')
    expect(wrapper.find('dialog[aria-label="Menu"]').exists()).toBe(false)
    expect(wrapper.find('[data-testid="kanri-space-picker"]').exists()).toBe(true)
  })

  it('opens the create form from the Spaces list New space button', async () => {
    setWidth(true)
    const wrapper = await mountShell('/s/alpha/overview')
    await openMenu(wrapper)
    await wrapper.get('[data-testid="kanri-menu-scope"]').trigger('click')
    await wrapper.get('[data-testid="picker-new-space"]').trigger('click')
    await flushPromises()
    expect(wrapper.vm.$route.fullPath).toBe('/admin/spaces?create=space')
    expect(wrapper.find('[data-testid="kanri-space-picker"]').exists()).toBe(false)
  })
})

describe('Layout screen navigation', () => {
  const rect = HTMLElement.prototype.getBoundingClientRect
  afterEach(() => { HTMLElement.prototype.getBoundingClientRect = rect })

  it('keeps the side navigation on the Layout screen at a wide window', async () => {
    HTMLElement.prototype.getBoundingClientRect = function () {
      return { width: 1280, height: 800, top: 0, left: 0, right: 1280, bottom: 800, x: 0, y: 0, toJSON() {} } as DOMRect
    }
    const wrapper = await mountShell('/admin/layout', 'layout')
    expect(wrapper.find('[data-testid="kanri-view-layout"]').exists()).toBe(true)
    expect(wrapper.find('.workspace-layout--horizontal').exists()).toBe(false)
  })
})
