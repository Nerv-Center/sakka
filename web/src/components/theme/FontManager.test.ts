import { afterEach, describe, it, expect, vi } from 'vitest'
import { flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
vi.mock('@/api/client', () => ({ uploadThemeFont: vi.fn(), deleteThemeFont: vi.fn(), triggerBuild: vi.fn() }))
import { deleteThemeFont, triggerBuild } from '@/api/client'
import ConfirmModal from '@/components/ui/ConfirmModal.vue'
import FontManager from './FontManager.vue'

const i18n = createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })

describe('FontManager remove button', () => {
  // The font rows take the accent tint on hover; the button draws its own danger tint so its text reads on it.
  it('draws the remove button on the danger tint on hover, not in a fixed red', () => {
    const w = mount(FontManager, {
      props: { families: [{ family: 'Inter', files: [{ filename: 'inter.woff2', format: 'woff2', weight: '400', style: 'normal', size: 4096 }] }], themeSlug: 'my-theme', readOnly: false },
      global: { plugins: [i18n] },
    })
    const button = w.findAll('button').find(b => b.find('svg').exists())!
    expect(button.classes()).toEqual(expect.arrayContaining(['hover:bg-admin-danger-soft', 'hover:text-admin-danger-text']))
    expect(button.classes().filter(c => /red/.test(c))).toEqual([])
  })
})

describe('FontManager delete button name', () => {
  it('names the file it deletes', () => {
    const w = mount(FontManager, {
      props: { families: [{ family: 'Inter', files: [{ filename: 'inter.woff2', format: 'woff2', weight: '400', style: 'normal', size: 4096 }] }], themeSlug: 'my-theme', readOnly: false },
      global: { plugins: [i18n] },
    })
    const button = w.findAll('button').find(b => b.find('svg').exists())!
    expect(button.attributes('aria-label')).toBe('Delete inter.woff2')
  })
})

describe('FontManager delete', () => {
  afterEach(() => vi.clearAllMocks())

  async function openDelete() {
    const w = mount(FontManager, {
      props: { families: [{ family: 'Inter', files: [{ filename: 'inter.woff2', format: 'woff2', weight: '400', style: 'normal', size: 4096 }] }], themeSlug: 'my-theme', readOnly: false },
      global: { plugins: [i18n], stubs: { teleport: true } },
      attachTo: document.body,
    })
    const button = w.findAll('button').find(b => b.find('svg').exists())!
    button.element.focus()
    await button.trigger('click')
    return w
  }
  const press = async (w: Awaited<ReturnType<typeof openDelete>>) => {
    await w.get('[data-testid="confirm-modal-confirm"]').trigger('click')
    await flushPromises()
  }

  it('asks first, naming the file and the theme, then deletes and rebuilds', async () => {
    const w = await openDelete()
    const modal = w.getComponent(ConfirmModal)
    expect(modal.get('h2').text()).toBe('Delete the font file “inter.woff2”?')
    expect(modal.findAll('p').map(p => p.text())).toEqual(['It is removed from the theme “my-theme”.', 'This cannot be undone.'])
    expect(modal.get('[data-testid="confirm-modal-confirm"]').text()).toBe('Delete')
    expect(deleteThemeFont).not.toHaveBeenCalled()
    await press(w)
    expect(deleteThemeFont).toHaveBeenCalledExactlyOnceWith('my-theme', 'inter.woff2')
    expect(triggerBuild).toHaveBeenCalledOnce()
    expect(w.emitted('refresh')).toHaveLength(2)
    expect(w.findComponent(ConfirmModal).exists()).toBe(false)
  })

  // A build takes seconds to a minute; the preview needs the second refresh.
  it('refreshes once the file is deleted and again when the build ends', async () => {
    let finish!: () => void
    vi.mocked(triggerBuild).mockReturnValueOnce(new Promise<void>(resolve => { finish = resolve }) as never)
    const w = await openDelete()
    await press(w)
    expect(triggerBuild).toHaveBeenCalledOnce()
    expect(w.emitted('refresh')).toHaveLength(1)
    finish()
    await flushPromises()
    expect(w.emitted('refresh')).toHaveLength(2)
  })

  it('takes the deleted file off the list, not one chosen meanwhile', async () => {
    let answer!: () => void
    vi.mocked(deleteThemeFont).mockReturnValueOnce(new Promise<void>(resolve => { answer = resolve }) as never)
    const file = (filename: string) => ({ filename, format: 'woff2', weight: '400', style: 'normal', size: 4096 })
    const w = mount(FontManager, {
      props: { families: [{ family: 'Inter', files: [file('a.woff2'), file('b.woff2')] }], themeSlug: 'my-theme', readOnly: false },
      global: { plugins: [i18n], stubs: { teleport: true } },
    })
    await w.get('[aria-label="Delete a.woff2"]').trigger('click')
    await press(w)
    await w.get('[aria-label="Delete b.woff2"]').trigger('click')
    answer()
    await flushPromises()
    expect(w.findAll('.font-mono').map(f => f.text())).toEqual(['b.woff2'])
  })

  it('takes each deleted file off the list before the list has reloaded, until it is uploaded again', async () => {
    const file = (filename: string) => ({ filename, format: 'woff2', weight: '400', style: 'normal', size: 4096 })
    const w = mount(FontManager, {
      props: { families: [{ family: 'Inter', files: [file('a.woff2'), file('b.woff2')] }, { family: 'Lora', files: [file('c.woff2')] }], themeSlug: 'my-theme', readOnly: false },
      global: { plugins: [i18n], stubs: { teleport: true } },
    })
    const listed = () => w.findAll('.font-mono').map(f => f.text())
    for (const name of ['a.woff2', 'c.woff2']) {
      await w.get(`[aria-label="Delete ${name}"]`).trigger('click')
      await press(w)
    }
    expect(listed()).toEqual(['b.woff2'])
    expect(w.text()).not.toContain('Lora')
    const picker = w.get<HTMLInputElement>('input[type="file"]')
    Object.defineProperty(picker.element, 'files', { value: [new File(['x'], 'a.woff2')], configurable: true })
    await picker.trigger('change')
    await flushPromises()
    expect(listed()).toEqual(['a.woff2', 'b.woff2'])
  })

  // The file's own button goes with the file.
  it('moves the focus to the file picker after a delete', async () => {
    const w = await openDelete()
    await press(w)
    const picker = w.get<HTMLInputElement>('input[type="file"]')
    // A picker without a box cannot take the focus in a browser.
    expect(picker.classes()).not.toContain('hidden')
    expect(document.activeElement === picker.element).toBe(true)
    w.unmount()
  })

  it('stays open with the error when the file is not deleted', async () => {
    vi.mocked(deleteThemeFont).mockRejectedValueOnce(new Error('disk full'))
    const w = await openDelete()
    await press(w)
    expect(w.getComponent(ConfirmModal).get('[role="alert"]').text()).toBe('disk full')
    expect(triggerBuild).not.toHaveBeenCalled()
  })

  // The file is gone by then; asking to delete it again could only fail.
  it('closes and reports the build when only the build fails', async () => {
    vi.mocked(triggerBuild).mockRejectedValueOnce(new Error('Build failed'))
    const w = await openDelete()
    await press(w)
    expect(w.findComponent(ConfirmModal).exists()).toBe(false)
    expect(w.get('[role="alert"]').text()).toBe('Build failed')
    expect(w.emitted('refresh')).toHaveLength(2)
  })
})
