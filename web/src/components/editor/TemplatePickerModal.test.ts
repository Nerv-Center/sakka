import { describe, it, expect, vi } from 'vitest'
import { mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '../../i18n/locales/en.json'
import TemplatePickerModal from './TemplatePickerModal.vue'
import type { NoteTemplate } from '@/composables/useTemplates'

const i18n = createI18n({
  legacy: false,
  locale: 'en',
  fallbackLocale: 'en',
  messages: { en },
})

const globalPlugins = { plugins: [i18n] }

function makeTemplates(slugs: string[]): NoteTemplate[] {
  return slugs.map(s => ({ slug: s, title: `Template ${s}`, body: `## ${s}\n\n` }))
}

function mountModal(props: { templates: NoteTemplate[] }) {
  return mount(TemplatePickerModal, {
    props,
    global: globalPlugins,
    attachTo: document.body,
  })
}

// EditorDialog uses <Teleport to="body">, so content is in document.body,
// not inside the component root. Query document.body directly.
function q(sel: string): HTMLElement | null {
  return document.body.querySelector(sel)
}

describe('TemplatePickerModal — render', () => {
  it('always shows the Blank note option', () => {
    const w = mountModal({ templates: [] })
    expect(q('[data-testid="template-blank"]')).not.toBeNull()
    w.unmount()
  })

  it('renders one row per template', () => {
    const w = mountModal({ templates: makeTemplates(['daily', 'standup']) })
    expect(q('[data-testid="template-daily"]')).not.toBeNull()
    expect(q('[data-testid="template-standup"]')).not.toBeNull()
    w.unmount()
  })

  it('shows template titles', () => {
    const w = mountModal({ templates: makeTemplates(['daily']) })
    const btn = q('[data-testid="template-daily"]')
    expect(btn?.textContent).toContain('Template daily')
    w.unmount()
  })
})

describe('TemplatePickerModal — interactions', () => {
  it('emits select with empty body when Blank is clicked', async () => {
    const w = mountModal({ templates: makeTemplates(['daily']) })
    const btn = q('[data-testid="template-blank"]') as HTMLElement
    btn.click()
    await vi.dynamicImportSettled?.()
    expect(w.emitted('select')).toBeTruthy()
    expect(w.emitted('select')![0]).toEqual([''])
    w.unmount()
  })

  it('emits select with template body when a template is clicked', async () => {
    const tpls = [{ slug: 'morning', title: 'Morning Pages', body: '## Morning\n\n' }]
    const w = mountModal({ templates: tpls })
    const btn = q('[data-testid="template-morning"]') as HTMLElement
    btn.click()
    await vi.dynamicImportSettled?.()
    expect(w.emitted('select')).toBeTruthy()
    expect(w.emitted('select')![0]).toEqual(['## Morning\n\n'])
    w.unmount()
  })

  it('emits close when the dialog close button is clicked', async () => {
    const w = mountModal({ templates: [] })
    // EditorDialog renders a close button with i-carbon-close
    const closeBtn = q('.i-carbon-close') as HTMLElement
    closeBtn.click()
    await vi.dynamicImportSettled?.()
    expect(w.emitted('close')).toBeTruthy()
    w.unmount()
  })
})
