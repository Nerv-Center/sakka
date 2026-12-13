import { describe, it, expect } from 'vitest'
import { mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import MediaCard from './MediaCard.vue'
import type { AdminMediaEntry } from '@/api/types'

const i18n = createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })

function file(overrides: Partial<AdminMediaEntry> = {}): AdminMediaEntry {
  return {
    filename: 'notes.pdf', content_type: 'application/pdf', size: 1024, sha256: 'abc', uploaded_at: 0,
    url: '/media/notes.pdf', backend: 'local', backend_kind: 'local', is_private: false, ...overrides,
  }
}

function mountCard(entry: AdminMediaEntry) {
  return mount(MediaCard, {
    props: { file: entry, selectMode: false, bulkSelected: new Set<string>(), hasMultipleBackends: true, activeSpace: 'example' },
    global: { plugins: [i18n], stubs: { RouterLink: true } },
  })
}

function badge(wrapper: ReturnType<typeof mountCard>, text: string) {
  return wrapper.findAll('[class*="badge--"]').find(el => el.text() === text)
}

// The chips sit on thumbnails; Badge fills are opaque and carry the dark and high contrast colours.
describe('MediaCard chips', () => {
  it('draws the System chip as the amber Badge', () => {
    const chip = badge(mountCard(file({ filename: '_meta/og.png' })), 'System')
    expect(chip).toBeDefined()
    expect(chip!.classes()).toContain('badge--amber')
  })

  it.each([['local', 'emerald'], ['s3', 'amber']])('draws the %s storage chip as the %s Badge', (backend, variant) => {
    const chip = badge(mountCard(file({ backend, backend_kind: backend as 'local' | 's3' })), backend)
    expect(chip, backend).toBeDefined()
    expect(chip!.classes()).toContain(`badge--${variant}`)
  })
})
