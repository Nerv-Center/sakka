import { describe, it, expect, afterEach, vi, beforeEach } from 'vitest'
import { ref } from 'vue'
import { createI18n } from 'vue-i18n'
import { mount, enableAutoUnmount, config } from '@vue/test-utils'
import en from '@/i18n/locales/en.json'
import SettingsPanel from './SettingsPanel.vue'
import type { SpaceInfo } from '@/api/types'

config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]

enableAutoUnmount(afterEach)

// ── useAuth mock ─────────────────────────────────────────────────────────────
// isAdmin must be a Vue ref so the template's `v-if="isAdmin"` reacts
// correctly when we flip the value between tests.
const mockIsAdmin = ref(false)

vi.mock('@/composables/useAuth', () => ({
  useAuth: () => ({ isAdmin: mockIsAdmin }),
}))

beforeEach(() => {
  mockIsAdmin.value = false
})

// ── Fixture ──────────────────────────────────────────────────────────────────
const SPACE: SpaceInfo = {
  slug: 'alpha', name: 'Alpha', description: null, theme: null, space_type: 'blog',
  category_count: 0,
  layout: null, cover: null, cover_remix_id: null,
  visibility: 'public', default_visibility: null, default_license: null,
  backend_name: null, git_remote: null,
}

function mountPanel(canManage: boolean) {
  return mount(SettingsPanel, {
    props: { space: SPACE, canManage },
    global: {
      stubs: {
        SettingsSurface: { props: ['scope'], template: '<div class="surface" :data-slug="scope?.slug" />' },
        PresentationSection: { props: ['space'], template: '<div class="presentation-section" />' },
        RouterLink: { props: ['to'], template: '<a :href="to"><slot /></a>' },
      },
    },
  })
}

// ── Tests ─────────────────────────────────────────────────────────────────────
describe('SettingsPanel', () => {
  it('renders the scope-aware SettingsSurface for a space-admin (passes the space scope)', () => {
    const w = mountPanel(true)
    const surface = w.get('.surface')
    expect(surface.attributes('data-slug')).toBe('alpha')
    expect(w.find('.members').exists()).toBe(false)
  })

  it('does NOT render the surface for a non-manager (read-only message)', () => {
    const w = mountPanel(false)
    expect(w.find('.surface').exists()).toBe(false)
    expect(w.find('[data-testid="kanri-settings-readonly"]').exists()).toBe(true)
  })

  it('shows the system-admin console cross-link when canManage=true and user is system admin', () => {
    mockIsAdmin.value = true
    const w = mountPanel(true)
    const link = w.find('[data-testid="space-console-link"]')
    expect(link.exists()).toBe(true)
    expect(link.attributes('href')).toContain('/admin/spaces/alpha')
  })

  it('hides the system-admin console cross-link for a space-admin who is NOT system admin', () => {
    mockIsAdmin.value = false
    const w = mountPanel(true)
    expect(w.find('[data-testid="space-console-link"]').exists()).toBe(false)
  })

  it('opens with the shared page header named for the section, for managers and readers alike', () => {
    for (const canManage of [true, false]) {
      const w = mountPanel(canManage)
      expect(w.findAll('h1').map(h => h.text())).toEqual(['Access & publishing'])
      expect(w.find('h2').exists()).toBe(false)
      expect(w.text()).not.toContain('alpha /')
    }
  })

  it('does not mount a page-level save footer', () => {
    const w = mountPanel(true)
    expect(w.findAll('button').some(button => /^(Save|Discard)$/.test(button.text()))).toBe(false)
  })
})
