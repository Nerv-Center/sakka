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
  it('keeps the compact pane switch beside functional Save actions', async () => {
    const w = mount(EditorTabStrip, {
      props: { activeTab: 'editor', attachmentsCount: 0, versionsCount: 0,
        canSave: true, isDirty: true, saveState: 'dirty', postStatus: 'published', hasScheduledDate: false },
      slots: { 'view-switch': '<button>Preview</button>' },
      global: { plugins: [i18n] },
    })
    expect(w.get('.view-switch').text()).toBe('Preview')
    await w.get('[data-testid="tab-save-btn"]').trigger('click')
    expect(w.emitted('update')).toHaveLength(1)
    expect(w.emitted('publish')).toBeUndefined()
    w.unmount()
  })
  function makeWrapper(overrides = {}) {
    return mount(EditorTabStrip, {
      props: {
        activeTab: 'editor',
        attachmentsCount: 3,
        versionsCount: 7,
        canSave: true,
        isDirty: false,
        saveState: 'saved',
        postStatus: 'draft',
        hasScheduledDate: false,
        ...overrides,
      },
      global: {
        plugins: [i18n],
      },
    })
  }

  it.each(['saved', 'dirty', 'saving', 'error'] as const)('announces the %s save state beside its actions', (saveState) => {
    const w = makeWrapper({ saveState })
    const labels = { saved: 'Saved', dirty: 'Unsaved', saving: 'Saving…', error: 'Save failed' }
    expect(w.find('[role="status"]').text()).toBe(labels[saveState])
    expect(w.find('[role="tablist"] [role="status"]').exists()).toBe(false)
  })

  it('does not say Saved before the document finishes loading', () => {
    const w = makeWrapper({ saveState: 'loading', canSave: false })
    expect(w.find('[role="status"]').exists()).toBe(false)
  })

  it('retries a failed save without changing the publication state', async () => {
    const w = makeWrapper({ saveState: 'error', postStatus: 'published', isDirty: false })
    const button = w.find('[data-testid="tab-save-btn"]')
    expect(button.text()).toBe('Retry')
    expect((button.element as HTMLButtonElement).disabled).toBe(false)
    await button.trigger('click')
    expect(w.emitted('update')).toHaveLength(1)
    expect(w.emitted('publish')).toBeUndefined()
  })

  it('shows status and a retry action in autosave mode', async () => {
    const w = makeWrapper({ showSaveActions: false, saveState: 'dirty' })
    expect(w.find('[role="status"]').text()).toBe('Unsaved')
    expect(w.find('[data-testid="tab-save-btn"]').exists()).toBe(false)
    await w.setProps({ saveState: 'error' })
    await w.find('[data-testid="tab-save-btn"]').trigger('click')
    expect(w.emitted('save-draft')).toHaveLength(1)
    expect(w.find('[data-testid="tab-publish-btn"]').exists()).toBe(false)
  })

  it('prevents repeated saves while a request is pending', async () => {
    const w = makeWrapper({ saveState: 'saving' })
    const button = w.find('[data-testid="tab-save-btn"]')
    expect((button.element as HTMLButtonElement).disabled).toBe(true)
    await button.trigger('click')
    expect(w.emitted('save-draft')).toBeUndefined()
  })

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

  it('shows Publish button only when post is a draft', () => {
    const draft = makeWrapper({ postStatus: 'draft' })
    expect(draft.find('[data-testid="tab-publish-btn"]').exists()).toBe(true)

    const published = makeWrapper({ postStatus: 'published' })
    expect(published.find('[data-testid="tab-publish-btn"]').exists()).toBe(false)

    const scheduled = makeWrapper({ postStatus: 'scheduled' })
    expect(scheduled.find('[data-testid="tab-publish-btn"]').exists()).toBe(false)
  })

  it('Publish button label is "Publish now" when no schedule date set', () => {
    const w = makeWrapper({ postStatus: 'draft', hasScheduledDate: false })
    expect(w.find('[data-testid="tab-publish-btn"]').text()).toMatch(/publish.*now/i)
  })

  it('Publish button label flips to "Schedule" when a schedule date is set', () => {
    const w = makeWrapper({ postStatus: 'draft', hasScheduledDate: true })
    expect(w.find('[data-testid="tab-publish-btn"]').text()).toMatch(/^schedule$/i)
  })

  it('Publish button emits publish when no schedule date set', async () => {
    const w = makeWrapper({ postStatus: 'draft', hasScheduledDate: false })
    await w.find('[data-testid="tab-publish-btn"]').trigger('click')
    expect(w.emitted('publish')).toHaveLength(1)
    expect(w.emitted('schedule')).toBeUndefined()
  })

  it('hides both Save and Publish buttons when showSaveActions=false (notes mode)', () => {
    const w = makeWrapper({ showSaveActions: false })
    expect(w.find('[data-testid="tab-save-btn"]').exists()).toBe(false)
    expect(w.find('[data-testid="tab-publish-btn"]').exists()).toBe(false)
  })

  it('shows Save and Publish by default (blog mode)', () => {
    const w = makeWrapper()
    expect(w.find('[data-testid="tab-save-btn"]').exists()).toBe(true)
    expect(w.find('[data-testid="tab-publish-btn"]').exists()).toBe(true)
  })

  it('Publish button emits schedule when a schedule date is set', async () => {
    const w = makeWrapper({ postStatus: 'draft', hasScheduledDate: true })
    await w.find('[data-testid="tab-publish-btn"]').trigger('click')
    expect(w.emitted('schedule')).toHaveLength(1)
    expect(w.emitted('publish')).toBeUndefined()
  })
})
