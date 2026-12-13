import { describe, it, expect, vi } from 'vitest'
import { mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
vi.mock('vue-router', () => ({ useRouter: () => ({ push: vi.fn() }) }))
import MediaDetailPanel from './MediaDetailPanel.vue'
import type { AdminMediaEntry } from '@/api/types'

const i18n = createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })

function file(overrides: Partial<AdminMediaEntry> = {}): AdminMediaEntry {
  return {
    filename: 'notes.pdf', content_type: 'application/pdf', size: 1024, sha256: 'abc', uploaded_at: 0,
    url: '/media/notes.pdf', backend: 'local', backend_kind: 'local', is_private: false, ...overrides,
  }
}

function mountPanel(selected: AdminMediaEntry) {
  return mount(MediaDetailPanel, {
    props: {
      files: [selected], bulkMode: false, bulkSelected: new Set<string>(), bulkDownloading: false, spaces: [],
      selected, hasMultipleBackends: false, usage: [], usageLoading: false,
      bulkMoveTarget: '', showBulkMoveModal: false, confirmBulkDelete: false, showUsageModal: false,
      singleMoveTarget: '', showSingleMoveModal: false, confirmDelete: false,
    },
    global: { plugins: [i18n] },
  })
}

describe('MediaDetailPanel visibility toggle', () => {
  // A private file's toggle takes the warning tint and text, which pass in every admin theme.
  it('draws a private file on the warning tint', () => {
    const w = mountPanel(file({ is_private: true }))
    const toggle = w.get('[data-testid="media-toggle-private-notes.pdf"]')
    expect(toggle.classes()).toEqual(expect.arrayContaining(['bg-admin-warning-soft', 'text-admin-warning-text']))
    expect(toggle.classes().filter(c => /amber/.test(c))).toEqual([])
  })

  // UnoCSS emits bg-transparent after the tint rules, so a second fill utility on the button wins over the state's fill.
  it.each([true, false])('gives the toggle one fill utility when is_private is %s', isPrivate => {
    const w = mountPanel(file({ is_private: isPrivate }))
    const fills = w.get('[data-testid="media-toggle-private-notes.pdf"]').classes().filter(c => /^bg-/.test(c))
    expect(fills).toHaveLength(1)
  })
})
