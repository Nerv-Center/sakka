import { describe, it, expect } from 'vitest'
import { mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '../../i18n/locales/en.json'
import EditorTabStrip from './EditorTabStrip.vue'

// Create a test instance of i18n
const i18n = createI18n({
  legacy: false,
  locale: 'en',
  fallbackLocale: 'en',
  messages: { en },
})

describe('EditorTabStrip', () => {
  function makeWrapper(overrides = {}) {
    return mount(EditorTabStrip, {
      props: {
        activeTab: 'editor',
        attachmentsCount: 3,
        versionsCount: 7,
        canSave: true,
        isDirty: false,
        saving: false,
        postStatus: 'draft',
        ...overrides,
      },
      global: {
        plugins: [i18n],
      },
    })
  }

  it('renders all four tabs', () => {
    const w = makeWrapper()
    expect(w.text()).toContain('Editor')
    expect(w.text()).toContain('Attachments')
    expect(w.text()).toContain('Versions')
    expect(w.text()).toContain('Settings')
  })

  it('shows counts on attachments and versions', () => {
    const w = makeWrapper()
    expect(w.find('[data-testid="tab-attachments"]').text()).toContain('3')
    expect(w.find('[data-testid="tab-versions"]').text()).toContain('7')
  })

  it('emits change-tab on tab click', async () => {
    const w = makeWrapper()
    await w.find('[data-testid="tab-settings"]').trigger('click')
    expect(w.emitted('change-tab')?.[0]).toEqual(['settings'])
  })

  it('shows "Save draft" button when draft', () => {
    const w = makeWrapper({ postStatus: 'draft' })
    expect(w.find('[data-testid="tab-save-btn"]').text()).toMatch(/save.*draft/i)
  })

  it('shows "Save" button when published', () => {
    const w = makeWrapper({ postStatus: 'published' })
    expect(w.find('[data-testid="tab-save-btn"]').text()).toMatch(/^save$/i)
  })

  it('save button disabled when not dirty (editing) and canSave true', () => {
    const w = makeWrapper({ postStatus: 'published', isDirty: false })
    expect((w.find('[data-testid="tab-save-btn"]').element as HTMLButtonElement).disabled).toBe(true)
  })

  it('save button emits save-draft when clicked in draft state', async () => {
    const w = makeWrapper()
    await w.find('[data-testid="tab-save-btn"]').trigger('click')
    expect(w.emitted('save-draft')).toHaveLength(1)
  })

  it('save button emits update when clicked in published state with dirty changes', async () => {
    const w = makeWrapper({ postStatus: 'published', isDirty: true })
    await w.find('[data-testid="tab-save-btn"]').trigger('click')
    expect(w.emitted('update')).toHaveLength(1)
  })
})
