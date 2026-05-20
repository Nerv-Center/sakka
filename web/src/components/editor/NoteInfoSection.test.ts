import { describe, it, expect } from 'vitest'
import { mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '../../i18n/locales/en.json'
import NoteInfoSection from './NoteInfoSection.vue'

const i18n = createI18n({
  legacy: false,
  locale: 'en',
  fallbackLocale: 'en',
  messages: { en },
})

const globalPlugins = { plugins: [i18n] }

describe('NoteInfoSection', () => {
  it('renders the slug', () => {
    const w = mount(NoteInfoSection, {
      props: { slug: 'my-cool-note', license: null },
      global: globalPlugins,
    })
    expect(w.text()).toContain('my-cool-note')
  })

  it('renders the license when provided', () => {
    const w = mount(NoteInfoSection, {
      props: { slug: 'my-note', license: 'CC-BY-4.0' },
      global: globalPlugins,
    })
    expect(w.text()).toContain('CC-BY-4.0')
  })

  it('falls back to defaultLicense when license is null', () => {
    const w = mount(NoteInfoSection, {
      props: { slug: 'my-note', license: null, defaultLicense: 'CC-BY-SA-4.0' },
      global: globalPlugins,
    })
    expect(w.text()).toContain('CC-BY-SA-4.0')
  })

  it('shows "(none)" when both license and defaultLicense are null', () => {
    const w = mount(NoteInfoSection, {
      props: { slug: 'my-note', license: null, defaultLicense: null },
      global: globalPlugins,
    })
    expect(w.text()).toContain('(none)')
  })

  it('shows "(none)" when license is null and defaultLicense is omitted', () => {
    const w = mount(NoteInfoSection, {
      props: { slug: 'my-note', license: null },
      global: globalPlugins,
    })
    expect(w.text()).toContain('(none)')
  })

  it('renders rename, license, and delete buttons', () => {
    const w = mount(NoteInfoSection, {
      props: { slug: 'my-note', license: null },
      global: globalPlugins,
    })
    expect(w.find('[data-testid="note-info-rename"]').exists()).toBe(true)
    expect(w.find('[data-testid="note-info-license"]').exists()).toBe(true)
    expect(w.find('[data-testid="note-info-delete"]').exists()).toBe(true)
  })

  it('emits rename-slug when rename button clicked', async () => {
    const w = mount(NoteInfoSection, {
      props: { slug: 'my-note', license: null },
      global: globalPlugins,
    })
    await w.find('[data-testid="note-info-rename"]').trigger('click')
    expect(w.emitted('rename-slug')).toBeTruthy()
  })

  it('emits change-license when license button clicked', async () => {
    const w = mount(NoteInfoSection, {
      props: { slug: 'my-note', license: null },
      global: globalPlugins,
    })
    await w.find('[data-testid="note-info-license"]').trigger('click')
    expect(w.emitted('change-license')).toBeTruthy()
  })

  it('emits delete when delete button clicked', async () => {
    const w = mount(NoteInfoSection, {
      props: { slug: 'my-note', license: null },
      global: globalPlugins,
    })
    await w.find('[data-testid="note-info-delete"]').trigger('click')
    expect(w.emitted('delete')).toBeTruthy()
  })
})
