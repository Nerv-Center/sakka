import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest'
import { mount, flushPromises, config } from '@vue/test-utils'
import { createRouter, createMemoryHistory } from 'vue-router'
import { defineComponent } from 'vue'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import { buildEditorIndex } from '@/settings/search-index'
import SettingsShell from '@/components/settings/SettingsShell.vue'
import SaveFooter from '@/components/ui/SaveFooter.vue'

// useEditorPrefs / useAdminTheme / useEditorTheme all read this on mount
// and on every setter call.
vi.mock('@/api/client', () => ({
  getUserPreferences: vi.fn().mockResolvedValue({ preferences: {} }),
  updateUserPreferences: vi.fn().mockResolvedValue({ preferences: {} }),
}))

import EditorSettingsPage from './EditorSettingsPage.vue'
import { getUserPreferences } from '@/api/client'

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
      // Cross-route jump target used by the "jump with a route" test below.
      { path: '/profile', component: Stub },
    ],
  })
}

async function mountPage(opts: { attachTo?: Element } = {}) {
  const router = makeRouter()
  router.push('/settings/editor')
  await router.isReady()
  const wrapper = mount(EditorSettingsPage, {
    global: { plugins: [router] },
    ...(opts.attachTo ? { attachTo: opts.attachTo } : {}),
  })
  await flushPromises()
  return { router, wrapper }
}

beforeEach(() => {
  vi.stubGlobal('localStorage', makeLocalStorageMock())
  vi.mocked(getUserPreferences).mockReset().mockResolvedValue({ preferences: {} })
})

afterEach(() => {
  vi.unstubAllGlobals()
})

describe('EditorSettingsPage — shell rail', () => {
  it('renders a rail item for every section, with the editor scope + foot labels', async () => {
    const { wrapper } = await mountPage()

    for (const id of ['layout', 'editor', 'appearance', 'accessibility']) {
      expect(wrapper.find(`[data-testid="shell-rail-item-${id}"]`).exists()).toBe(true)
    }
    const shell = wrapper.findComponent(SettingsShell)
    expect(shell.props('scopeLabel')).toBe(t('settings.scopeEditor'))
    expect(shell.props('footLabel')).toBe(t('settings.editorRailFoot'))
  })

  it('defaults to the Layout section', async () => {
    const { wrapper } = await mountPage()
    expect(wrapper.find('[data-setting-id="outline-position"]').exists()).toBe(true)
  })

  it('shows the content header (eyebrow, H2, lede) for the active section', async () => {
    const { wrapper } = await mountPage()
    expect(wrapper.text()).toContain(`${t('settings.editorEyebrow')} · ${t('editor.editorSettingsDialog.catLayout')}`)
    expect(wrapper.find('h2.content-h2').text()).toBe(t('editor.editorSettingsDialog.catLayout'))
    expect(wrapper.text()).toContain(t('settings.editorLedes.layout'))
  })

  it('shows the auto-save chip', async () => {
    const { wrapper } = await mountPage()
    expect(wrapper.text()).toContain(t('settings.editorAutosaveChip'))
  })

  it('renders no SaveFooter (auto-save doctrine, not explicit-save)', async () => {
    const { wrapper } = await mountPage()
    expect(wrapper.findComponent(SaveFooter).exists()).toBe(false)
  })
})

describe('EditorSettingsPage — section switching', () => {
  it('clicking each rail item mounts that section', async () => {
    const { wrapper } = await mountPage()

    await wrapper.find('[data-testid="shell-rail-item-editor"]').trigger('click')
    expect(wrapper.find('[data-setting-id="word-wrap"]').exists()).toBe(true)
    expect(wrapper.find('h2.content-h2').text()).toBe(t('editor.editorSettingsDialog.catEditor'))

    await wrapper.find('[data-testid="shell-rail-item-appearance"]').trigger('click')
    expect(wrapper.find('[data-setting-id="theme-mode"]').exists()).toBe(true)

    await wrapper.find('[data-testid="shell-rail-item-accessibility"]').trigger('click')
    expect(wrapper.find('[data-setting-id="tab-moves-focus"]').exists()).toBe(true)

    await wrapper.find('[data-testid="shell-rail-item-layout"]').trigger('click')
    expect(wrapper.find('[data-setting-id="outline-position"]').exists()).toBe(true)
  })
})

describe('EditorSettingsPage — search drives the provided settingsSearchContext', () => {
  it('a query matching only an appearance entry auto-switches to Appearance and hides non-matching rows', async () => {
    const { wrapper } = await mountPage()

    // "Seed color" is the 'seed' entry's exact label — matches nothing else.
    await wrapper.find('[data-testid="settings-search-input"]').setValue('Seed color')
    await flushPromises()

    const seedRow = wrapper.find('[data-setting-id="seed"]')
    expect(seedRow.exists()).toBe(true)
    expect((seedRow.element as HTMLElement).style.display).not.toBe('none')

    const themeModeRow = wrapper.find('[data-setting-id="theme-mode"]')
    expect(themeModeRow.exists()).toBe(true)
    expect((themeModeRow.element as HTMLElement).style.display).toBe('none')
  })

  it('clearing the query restores every row', async () => {
    const { wrapper } = await mountPage()
    const input = wrapper.find('[data-testid="settings-search-input"]')

    await input.setValue('Seed color')
    await flushPromises()
    await input.setValue('')
    await flushPromises()

    const themeModeRow = wrapper.find('[data-setting-id="theme-mode"]')
    expect((themeModeRow.element as HTMLElement).style.display).not.toBe('none')
  })
})

describe('EditorSettingsPage — jump', () => {
  let scrollIntoViewSpy: ReturnType<typeof vi.fn<Element['scrollIntoView']>>

  beforeEach(() => {
    scrollIntoViewSpy = vi.fn<Element['scrollIntoView']>()
    Element.prototype.scrollIntoView = scrollIntoViewSpy
    // Deterministic, synchronous rAF — same technique SettingsPage.test.ts
    // uses so the jump handler's DOM query runs within this tick.
    vi.stubGlobal('requestAnimationFrame', (cb: FrameRequestCallback) => { cb(0); return 0 })
  })

  it('jump on the editor-fab-visible entry navigates to /profile, without scrolling', async () => {
    const routeEntry = buildEditorIndex(t).find(e => e.route)!
    const { router, wrapper } = await mountPage({ attachTo: document.body })

    await wrapper.find('[data-testid="settings-search-input"]').setValue(routeEntry.label)
    await flushPromises()
    await wrapper.find(`[data-testid="search-hit-${routeEntry.id}"]`).trigger('click')
    await flushPromises()

    expect(router.currentRoute.value.path).toBe(routeEntry.route)
    expect(scrollIntoViewSpy).not.toHaveBeenCalled()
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
    const jumpEntry = buildEditorIndex(t).find(e => e.id === 'rail-style')!
    const { wrapper } = await mountPage({ attachTo: document.body })

    await wrapper.find('[data-testid="settings-search-input"]').setValue(jumpEntry.label)
    await flushPromises()
    await wrapper.find(`[data-testid="search-hit-${jumpEntry.id}"]`).trigger('click')
    await flushPromises()

    const target = document.querySelector('[data-setting-id="rail-style"]')
    expect(target).not.toBeNull()
    expect(scrollIntoViewSpy).toHaveBeenCalledWith({ block: 'center', behavior: 'smooth' })
    expect(target?.classList.contains('setting-highlight')).toBe(true)
    wrapper.unmount()
  })
})

describe('EditorSettingsPage — mount-time load', () => {
  it('calls getUserPreferences on mount (useEditorPrefs load())', async () => {
    await mountPage()
    expect(vi.mocked(getUserPreferences)).toHaveBeenCalled()
  })
})
