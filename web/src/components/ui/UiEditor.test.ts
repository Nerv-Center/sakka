import { describe, it, expect } from 'vitest'
import { nextTick } from 'vue'
import { mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import UiEditor from './UiEditor.vue'

const i18n = createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })

function render(busy: boolean, extra: Record<string, unknown> = {}) {
  return mount(UiEditor, {
    props: {
      groups: [{ key: 'colors', label: 'Colors', icon: 'i-carbon-color-palette' }],
      activeGroup: 'colors',
      isDirty: false,
      saving: false,
      saveStatus: 'idle',
      busy,
      ...extra,
    },
    slots: { config: '<input class="field">' },
    global: { plugins: [i18n] },
  })
}

describe('UiEditor', () => {
  // A load that replaces the controls' values would overwrite an edit made
  // while it runs, so the controls take no input until it ends.
  it('takes no input in the controls while busy', () => {
    const body = render(true).get('.panel-body')
    expect(body.attributes('inert')).toBeDefined()
    expect(body.attributes('aria-busy')).toBe('true')
  })

  it('takes input when not busy', () => {
    const body = render(false).get('.panel-body')
    expect(body.attributes('inert')).toBeUndefined()
    expect(body.attributes('aria-busy')).toBeUndefined()
  })

  describe('publishes', () => {
    const buttons = (w: ReturnType<typeof render>) => w.findAll('button').map(b => b.text())

    it('reads Unpublished changes and Publish when edited', () => {
      const w = render(false, { publishes: true, isDirty: true })
      expect(w.get('[data-testid="publish-state"]').text()).toBe('Unpublished changes')
      expect(buttons(w)).toContain('Publish')
      expect(buttons(w)).not.toContain('Save')
    })

    it('reads Published when nothing is pending', () => {
      expect(render(false, { publishes: true }).get('[data-testid="publish-state"]').text()).toBe('Published')
    })

    it('reads Publishing while saving and drops the building indicator', () => {
      const w = render(false, { publishes: true, isDirty: true, saving: true, building: true })
      expect(buttons(w)).toContain('Publishing…')
      expect(w.text()).not.toContain('Building')
    })

    it('shows the publish failure', () => {
      const w = render(false, { publishes: true, isDirty: true, saveStatus: 'error' })
      expect(w.get('[data-testid="publish-state"]').text()).toBe('Publish failed. The previous version is still live.')
    })

    it('lets a failed publish be retried with nothing edited', async () => {
      const w = render(false, { publishes: true, isDirty: false, saveStatus: 'error' })
      const publish = w.findAll('button').find(b => b.text() === 'Publish')!
      expect(publish.attributes('disabled')).toBeUndefined()
      window.dispatchEvent(new KeyboardEvent('keydown', { key: 's', ctrlKey: true }))
      await nextTick(); await nextTick()
      expect(w.emitted('save')).toHaveLength(1)
      w.unmount()
    })

    it('keeps Publish disabled with nothing edited and no failure', async () => {
      const w = render(false, { publishes: true, isDirty: false })
      expect(w.findAll('button').find(b => b.text() === 'Publish')!.attributes('disabled')).toBeDefined()
      window.dispatchEvent(new KeyboardEvent('keydown', { key: 's', ctrlKey: true }))
      await nextTick(); await nextTick()
      expect(w.emitted('save')).toBeUndefined()
      w.unmount()
    })

    it('shows no publish status for a read-only editor with edits', () => {
      const w = render(false, { publishes: true, isDirty: true, readOnly: true })
      expect(w.get('[data-testid="publish-state"]').text()).toBe('Published')
    })
  })

  it('keeps the Save wording without publishes', () => {
    const w = render(false, { isDirty: true })
    expect(w.find('[data-testid="publish-state"]').exists()).toBe(false)
    expect(w.text()).toContain('Unsaved changes')
    expect(w.findAll('button').map(b => b.text())).toContain('Save')
  })

  it('hides Refresh with hideRefresh and shows it otherwise', () => {
    expect(render(false).findAll('button').map(b => b.text())).toContain('Refresh')
    expect(render(false, { hideRefresh: true }).findAll('button').map(b => b.text())).not.toContain('Refresh')
  })
})
