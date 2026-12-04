import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest'
import { mount, flushPromises, config } from '@vue/test-utils'
import { createRouter, createMemoryHistory, type RouteRecordRaw } from 'vue-router'
import { defineComponent } from 'vue'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import { buildEditorIndex } from '@/settings/search-index'
import PageHeader from '@/components/ui/PageHeader.vue'
import SettingsShell from '@/components/settings/SettingsShell.vue'

// useEditorPrefs / useAdminTheme / useEditorTheme all read this on mount
// and on every setter call.
// The Profile section also loads passkeys and the two-factor status.
vi.mock('@/api/client', () => ({
  getUserPreferences: vi.fn().mockResolvedValue({ preferences: {} }),
  patchUserSettings: vi.fn().mockResolvedValue({ values: {}, restart_required: [] }),
  listPasskeys: vi.fn().mockResolvedValue([]),
  getTotpStatus: vi.fn().mockResolvedValue({ enabled: false, enrolled_at: null }),
}))

import UserSettingsPage from './UserSettingsPage.vue'
import { getUserPreferences } from '@/api/client'
import { router as appRouter } from '@/router'
import { useAuth } from '@/composables/useAuth'

const i18n = createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })
const t = i18n.global.t
config.global.plugins = [i18n]

function makeLocalStorageMock(): Storage {
  const store = new Map<string, string>()
  return {
    getItem: (key: string) => store.get(key) ?? null,
    setItem: (key: string, value: string) => { store.set(key, String(value)) },
    removeItem: (key: string) => { store.delete(key) },
    clear: () => { store.clear() },
    get length() { return store.size },
    key: (index: number) => [...store.keys()][index] ?? null,
  }
}

const Stub = defineComponent({ template: '<div>stub</div>' })

function makeRouter() {
  return createRouter({
    history: createMemoryHistory(),
    routes: [
      { path: '/settings/editor', component: Stub },
    ],
  })
}

// A router built from the app's own /profile and /settings/editor records,
// so the tests exercise the real components and route props.
function makeAppRouter() {
  const records = ['/profile', '/settings/editor'].map((path) => {
    const record = appRouter.getRoutes().find(r => r.path === path)!
    return { path, component: record.components!.default!, props: record.props.default } satisfies RouteRecordRaw
  })
  return createRouter({ history: createMemoryHistory(), routes: records })
}

async function mountAt(path: string) {
  const router = makeAppRouter()
  router.push(path)
  await router.isReady()
  const wrapper = mount({ template: '<RouterView />' }, { global: { plugins: [router] } })
  await flushPromises()
  return { router, wrapper }
}

async function mountPage(opts: { attachTo?: Element } = {}) {
  const router = makeRouter()
  router.push('/settings/editor')
  await router.isReady()
  const wrapper = mount(UserSettingsPage, {
    global: { plugins: [router] },
    ...(opts.attachTo ? { attachTo: opts.attachTo } : {}),
  })
  await flushPromises()
  return { router, wrapper }
}

beforeEach(() => {
  vi.stubGlobal('localStorage', makeLocalStorageMock())
  vi.mocked(getUserPreferences).mockReset().mockResolvedValue({ preferences: {} })
  useAuth().user.value = { id: 1, username: 'flynn', role: 'admin', display_name: 'Flynn', public_contributions: false }
})

afterEach(() => {
  vi.unstubAllGlobals()
})

describe('UserSettingsPage — shell rail', () => {
  it('lists Profile, Layout, Editor, Appearance and Accessibility under Your settings', async () => {
    const { wrapper } = await mountPage()

    const shell = wrapper.findComponent(SettingsShell)
    expect(shell.props('scopeLabel')).toBe('Your settings')
    expect(shell.props('footLabel')).toBeUndefined()
    const sections = shell.props('sections') as { id: string, label: string, icon: string }[]
    expect(sections.map(s => s.label)).toEqual(['Profile', 'Layout', 'Editor', 'Appearance', 'Accessibility'])
    expect(sections[0]).toMatchObject({ id: 'profile', icon: 'i-carbon-user' })
    for (const { id } of sections) {
      expect(wrapper.find(`[data-testid="shell-rail-item-${id}"]`).exists()).toBe(true)
    }
  })

  it('defaults to the Layout section', async () => {
    const { wrapper } = await mountPage()
    expect(wrapper.find('[data-setting-id="sidebar-side"]').exists()).toBe(true)
  })

  it('shows one content heading for the active section', async () => {
    const { wrapper } = await mountPage()
    expect(wrapper.find('.eyebrow').exists()).toBe(false)
    expect(wrapper.find('h1').text()).toBe(t('editor.editorSettingsDialog.catLayout'))
    expect(wrapper.find('.lede').exists()).toBe(false)
  })

  it('titles the shared page header with the section and drops the serif heading', async () => {
    const { wrapper } = await mountPage()
    expect(wrapper.findAll('h1')).toHaveLength(1)
    expect(wrapper.getComponent(PageHeader).get('h1').text()).toBe(t('editor.editorSettingsDialog.catLayout'))
    expect(wrapper.find('h2.content-h2').exists()).toBe(false)
  })

  it('does not repeat save behavior in a status chip', async () => {
    const { wrapper } = await mountPage()
    expect(wrapper.text()).not.toContain(t('settings.editorAutosaveChip'))
  })

})

describe('UserSettingsPage — routes', () => {
  it('opens Profile from /profile and Layout from /settings/editor', async () => {
    const profile = await mountAt('/profile')
    expect(profile.wrapper.find('h1').text()).toBe('Profile')
    expect(profile.wrapper.find('[data-setting-id="display_name"]').exists()).toBe(true)
    profile.wrapper.unmount()

    const editor = await mountAt('/settings/editor')
    expect(editor.wrapper.find('h1').text()).toBe('Layout')
    expect(editor.wrapper.find('[data-setting-id="sidebar-side"]').exists()).toBe(true)
    editor.wrapper.unmount()
  })

  it('following a link to /settings/editor from /profile shows Layout', async () => {
    const { router, wrapper } = await mountAt('/profile')
    await router.push('/settings/editor')
    await flushPromises()
    expect(wrapper.find('h1').text()).toBe('Layout')
    expect(wrapper.find('[data-setting-id="sidebar-side"]').exists()).toBe(true)
    wrapper.unmount()
  })

  it('has no link in the Profile heading', async () => {
    const { wrapper } = await mountAt('/profile')
    const headings = wrapper.findAll('h1').filter(h => h.text() === 'Profile')
    expect(headings).toHaveLength(1)
    expect(headings[0]!.find('a').exists()).toBe(false)
    expect(wrapper.find('a[href$="/settings/editor"]').exists()).toBe(false)
    wrapper.unmount()
  })
})

describe('UserSettingsPage — section in the URL', () => {
  it('a rail click puts the section in the URL', async () => {
    const { router, wrapper } = await mountAt('/profile')
    await wrapper.find('[data-testid="shell-rail-item-editor"]').trigger('click')
    await flushPromises()
    expect(router.currentRoute.value.path).toBe('/profile')
    expect(router.currentRoute.value.query.section).toBe('editor')
    expect(wrapper.find('h1').text()).toBe('Editor')
    const url = router.currentRoute.value.fullPath
    wrapper.unmount()

    // A reload of that URL opens the same section.
    const reloaded = await mountAt(url)
    expect(reloaded.wrapper.find('h1').text()).toBe('Editor')
    reloaded.wrapper.unmount()
  })

  it("the account menu's Profile shows Profile after a rail switch", async () => {
    const { router, wrapper } = await mountAt('/profile')
    await wrapper.find('[data-testid="shell-rail-item-editor"]').trigger('click')
    await flushPromises()
    await router.push('/profile')
    await flushPromises()
    expect(wrapper.find('h1').text()).toBe('Profile')
    wrapper.unmount()
  })

  it("an unknown section in the URL opens the route's own section", async () => {
    const profile = await mountAt('/profile?section=nonsense')
    expect(profile.wrapper.find('h1').text()).toBe('Profile')
    profile.wrapper.unmount()

    const editor = await mountAt('/settings/editor?section=nonsense')
    expect(editor.wrapper.find('h1').text()).toBe('Layout')
    editor.wrapper.unmount()
  })
})

describe('UserSettingsPage — section switching', () => {
  it('clicking each rail item mounts that section', async () => {
    const { wrapper } = await mountPage()

    await wrapper.find('[data-testid="shell-rail-item-editor"]').trigger('click')
    expect(wrapper.find('[data-setting-id="word-wrap"]').exists()).toBe(true)
    expect(wrapper.find('h1').text()).toBe(t('editor.editorSettingsDialog.catEditor'))

    await wrapper.find('[data-testid="shell-rail-item-appearance"]').trigger('click')
    expect(wrapper.find('[data-setting-id="admin-theme-mode"]').exists()).toBe(true)

    await wrapper.find('[data-testid="shell-rail-item-accessibility"]').trigger('click')
    expect(wrapper.find('[data-setting-id="tab-moves-focus"]').exists()).toBe(true)

    await wrapper.find('[data-testid="shell-rail-item-layout"]').trigger('click')
    expect(wrapper.find('[data-setting-id="sidebar-side"]').exists()).toBe(true)
  })
})

describe('UserSettingsPage — search drives the provided settingsSearchContext', () => {
  it('a query matching only an appearance entry auto-switches to Appearance and hides non-matching rows', async () => {
    const { wrapper } = await mountPage()

    await wrapper.find('[data-testid="settings-search-input"]').setValue('Color palette')
    await flushPromises()

    const seedRow = wrapper.find('[data-setting-id="admin-theme-seed"]')
    expect(seedRow.exists()).toBe(true)
    expect((seedRow.element as HTMLElement).style.display).not.toBe('none')

    const themeModeRow = wrapper.find('[data-setting-id="admin-theme-mode"]')
    expect(themeModeRow.exists()).toBe(true)
    expect((themeModeRow.element as HTMLElement).style.display).toBe('none')
  })

  it('clearing the query restores every row', async () => {
    const { wrapper } = await mountPage()
    const input = wrapper.find('[data-testid="settings-search-input"]')

    await input.setValue('Color palette')
    await flushPromises()
    await input.setValue('')
    await flushPromises()

    const themeModeRow = wrapper.find('[data-setting-id="admin-theme-mode"]')
    expect((themeModeRow.element as HTMLElement).style.display).not.toBe('none')
  })
})

describe('UserSettingsPage — jump', () => {
  let scrollIntoViewSpy: ReturnType<typeof vi.fn<Element['scrollIntoView']>>

  beforeEach(() => {
    scrollIntoViewSpy = vi.fn<Element['scrollIntoView']>()
    Element.prototype.scrollIntoView = scrollIntoViewSpy
    // Deterministic, synchronous rAF — same technique SettingsPage.test.ts
    // uses so the jump handler's DOM query runs within this tick.
    vi.stubGlobal('requestAnimationFrame', (cb: FrameRequestCallback) => { cb(0); return 0 })
  })

  it('the floating button setting is found under Profile', async () => {
    const fabEntry = buildEditorIndex(t).find(e => e.id === 'editor_fab_visible')!
    const { router, wrapper } = await mountPage({ attachTo: document.body })

    await wrapper.find('[data-testid="settings-search-input"]').setValue(fabEntry.label)
    await flushPromises()
    await wrapper.find(`[data-testid="search-hit-${fabEntry.id}"]`).trigger('click')
    await flushPromises()

    expect(router.currentRoute.value.path).toBe('/settings/editor')
    expect(wrapper.find('h1').text()).toBe('Profile')
    const target = document.querySelector('[data-setting-id="editor_fab_visible"]')
    expect(target?.classList.contains('setting-highlight')).toBe(true)
    expect(scrollIntoViewSpy).toHaveBeenCalledWith({ block: 'center', behavior: 'smooth' })
    wrapper.unmount()
  })

  it('jump on an entry with no route switches to its section, then scrolls to and highlights it', async () => {
    // font-size belongs to 'editor'; the page starts on 'layout', so a
    // successful jump proves the section switch actually happened.
    const jumpEntry = buildEditorIndex(t).find(e => e.id === 'font-size')!
    const { wrapper } = await mountPage({ attachTo: document.body })

    await wrapper.find('[data-testid="settings-search-input"]').setValue(jumpEntry.label)
    await flushPromises()
    await wrapper.find(`[data-testid="search-hit-${jumpEntry.id}"]`).trigger('click')
    await flushPromises()

    expect(wrapper.find('[data-setting-id="word-wrap"]').exists()).toBe(true)
    expect(scrollIntoViewSpy).toHaveBeenCalledWith({ block: 'center', behavior: 'smooth' })
    const target = document.querySelector('[data-setting-id="font-size"]')
    expect(target?.classList.contains('setting-highlight')).toBe(true)
    wrapper.unmount()
  })

  it('jump to an anchor inside the collapsed Advanced disclosure opens it and lands', async () => {
    // rail-style renders inside AppearanceSettings' Advanced disclosure,
    // which is closed by default — its anchor is not in the DOM until the
    // jump handler pops the disclosure via the exposed expandAdvanced().
    const jumpEntry = buildEditorIndex(t).find(e => e.id === 'admin-rail-style')!
    const { wrapper } = await mountPage({ attachTo: document.body })

    await wrapper.find('[data-testid="settings-search-input"]').setValue(jumpEntry.label)
    await flushPromises()
    await wrapper.find(`[data-testid="search-hit-${jumpEntry.id}"]`).trigger('click')
    await flushPromises()

    const target = document.querySelector('[data-setting-id="admin-rail-style"]')
    expect(target).not.toBeNull()
    expect(scrollIntoViewSpy).toHaveBeenCalledWith({ block: 'center', behavior: 'smooth' })
    expect(target?.classList.contains('setting-highlight')).toBe(true)
    wrapper.unmount()
  })
})

describe('UserSettingsPage — mount-time load', () => {
  it('calls getUserPreferences on mount (useEditorPrefs load())', async () => {
    await mountPage()
    expect(vi.mocked(getUserPreferences)).toHaveBeenCalled()
  })
})
