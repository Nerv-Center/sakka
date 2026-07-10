import { describe, it, expect } from 'vitest'
import { mount } from '@vue/test-utils'
import EditorDialog from './EditorDialog.vue'

function mountDialog(props: Record<string, unknown> = {}) {
  return mount(EditorDialog, {
    props: { title: 'Test dialog', ...props },
    slots: { default: '<p>body</p>' },
    global: { stubs: { Teleport: true } },
  })
}

describe('EditorDialog', () => {
  it('renders the title and emits close from the X button', async () => {
    const w = mountDialog()
    expect(w.text()).toContain('Test dialog')
    await w.find('button').trigger('click')
    expect(w.emitted('close')).toBeTruthy()
  })

  it('default sizes stay height-capped dialogs', () => {
    const w = mountDialog({ size: 'lg' })
    const panel = w.find('.bg-admin-surface')
    expect(panel.classes()).toContain('max-h-[85vh]')
    expect(panel.classes()).not.toContain('h-full')
  })

  it("size 'full' fills the viewport instead of capping height", () => {
    const w = mountDialog({ size: 'full' })
    const panel = w.find('.bg-admin-surface')
    expect(panel.classes()).toContain('h-full')
    expect(panel.classes()).toContain('max-w-none')
    expect(panel.classes()).not.toContain('max-h-[85vh]')
  })
})
