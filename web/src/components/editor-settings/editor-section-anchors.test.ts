import { describe, it, expect, vi, beforeEach } from 'vitest'
import { mount, flushPromises } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import { buildEditorIndex } from '@/settings/search-index'
import LayoutSection from './LayoutSection.vue'
import EditorSection from './EditorSection.vue'
import AccessibilitySection from './AccessibilitySection.vue'
import AppearanceSettings from '@/components/editor/AppearanceSettings.vue'
import ProfileSection from './ProfileSection.vue'
import { useAuth } from '@/composables/useAuth'

// Both useEditorPrefs and useAdminTheme/useEditorTheme (pulled in by
// AccessibilitySection/AppearanceSettings) read this at module load and on
// every setter call — mocked so mounting never hits the network, matching
// useAdminTheme.test.ts / useEditorTheme.test.ts's own setup. ProfileSection
// also loads passkeys and the two-factor status on mount.
vi.mock('@/api/client', () => ({
  getUserPreferences: vi.fn().mockResolvedValue({ preferences: {} }),
  patchUserSettings: vi.fn().mockResolvedValue({ values: {}, restart_required: [] }),
  listPasskeys: vi.fn().mockResolvedValue([]),
  getTotpStatus: vi.fn().mockResolvedValue({ enabled: false, enrolled_at: null }),
}))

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

const i18n = createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })
const t = i18n.global.t

/** Every data-setting-id the mounted section must expose, per the editor
 *  search index. Derived from search-index.ts rather than hand-typed, so a
 *  future entry added there without a matching data-setting-id fails here
 *  automatically — same contract as pages/settings/section-anchors.test.ts
 *  for the admin hub. */
function anchorsFor(sectionId: string): string[] {
  return buildEditorIndex(t)
    .filter(e => e.sectionId === sectionId)
    .map(e => e.id)
}

function expectAnchors(wrapper: ReturnType<typeof mount>, sectionId: string, componentName: string) {
  const anchors = anchorsFor(sectionId)
  expect(anchors.length, `no search-index entries found for section "${sectionId}" — anchorsFor() likely drifted from search-index.ts`).toBeGreaterThan(0)
  for (const id of anchors) {
    expect(wrapper.find(`[data-setting-id="${id}"]`).exists(), `missing data-setting-id="${id}" in ${componentName}`).toBe(true)
  }
}

beforeEach(() => {
  vi.stubGlobal('localStorage', makeLocalStorageMock())
})

describe('editor settings section anchors (pins every buildEditorIndex entry to a real DOM element)', () => {
  it('ProfileSection covers every "profile" entry', async () => {
    useAuth().user.value = { id: 1, username: 'flynn', role: 'admin', display_name: 'Flynn', public_contributions: false }
    const wrapper = mount(ProfileSection, { global: { plugins: [i18n], stubs: { Teleport: true } } })
    await flushPromises()
    expectAnchors(wrapper, 'profile', 'ProfileSection')
  })

  it('LayoutSection covers every "layout" entry', () => {
    const wrapper = mount(LayoutSection, { global: { plugins: [i18n] } })
    expectAnchors(wrapper, 'layout', 'LayoutSection')
  })

  it('EditorSection covers every "editor" entry', () => {
    const wrapper = mount(EditorSection, { global: { plugins: [i18n] } })
    expectAnchors(wrapper, 'editor', 'EditorSection')
  })

  it('AccessibilitySection covers every "accessibility" entry', () => {
    const wrapper = mount(AccessibilitySection, { global: { plugins: [i18n] } })
    expectAnchors(wrapper, 'accessibility', 'AccessibilitySection')
  })

  it('AppearanceSettings covers every "appearance" entry', () => {
    const wrapper = mount(AppearanceSettings, { global: { plugins: [i18n] } })
    expectAnchors(wrapper, 'appearance', 'AppearanceSettings')
  })
})
