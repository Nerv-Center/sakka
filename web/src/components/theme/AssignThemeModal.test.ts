import { afterEach, describe, expect, it, vi } from 'vitest'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'

vi.mock('@/api/client', () => ({
  listSpaces: vi.fn(async () => [{ slug: 'example', name: 'Example', space_type: 'blog' }]),
  getThemeAssignments: vi.fn(async () => [['default', 'vanilla-base']]),
  getSettings: vi.fn(async () => ({ config: { default_theme: 'editorial', homepage_theme: 'editorial' } })),
  setThemeAssignment: vi.fn(),
  deleteThemeAssignment: vi.fn(),
}))

import AssignThemeModal from './AssignThemeModal.vue'
import { deleteThemeAssignment, setThemeAssignment } from '@/api/client'

enableAutoUnmount(afterEach)
afterEach(() => vi.clearAllMocks())

async function render() {
  const wrapper = mount(AssignThemeModal, {
    props: { theme: 'harbour' },
    global: {
      plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })],
      stubs: { teleport: true },
    },
    attachTo: document.body,
  })
  await flushPromises()
  return wrapper
}

// The homepage theme is set in Settings, Appearance only; the homepage never
// reads an assignment, so the dialog doesn't offer one.
describe('AssignThemeModal', () => {
  it('offers no Homepage assignment', async () => {
    const wrapper = await render()
    const rows = wrapper.findAll('.assign-row').map(row => row.find('.text-sm').text())
    expect(rows).toEqual(['Login', 'Invitation', 'Example'])
    // A scope without its own row renders with the site default setting.
    expect(wrapper.text()).not.toContain('Unchecked items')
    expect(wrapper.findAll('.assign-current').map(c => c.text())).toEqual(['editorial', 'editorial', 'editorial'])
  })

  // The space bar on a checkbox reaches the page as a change event only.
  it('saves when a box changes', async () => {
    const wrapper = await render()
    const box = wrapper.findAll<HTMLInputElement>('input[type="checkbox"]')[2]!

    await box.setValue(true)
    await flushPromises()
    expect(setThemeAssignment).toHaveBeenCalledExactlyOnceWith('space.example', 'harbour')
    expect(wrapper.emitted('changed')).toHaveLength(1)
    expect(wrapper.findAll('.assign-current')[2]!.text()).toBe('harbour')

    await box.setValue(false)
    await flushPromises()
    expect(deleteThemeAssignment).toHaveBeenCalledExactlyOnceWith('space.example')
    expect(wrapper.findAll('.assign-current')[2]!.text()).toBe('editorial')
  })

  it('saves once for a click on the row and once for a click on the box', async () => {
    const wrapper = await render()
    await wrapper.findAll('.assign-row')[0]!.trigger('click')
    await flushPromises()
    expect(setThemeAssignment).toHaveBeenCalledExactlyOnceWith('login', 'harbour')
    await wrapper.findAll('input[type="checkbox"]')[1]!.trigger('click')
    await flushPromises()
    expect(vi.mocked(setThemeAssignment).mock.calls).toEqual([['login', 'harbour'], ['invitation', 'harbour']])
    expect(deleteThemeAssignment).not.toHaveBeenCalled()
  })

  it('records the theme it sent when the theme prop changes meanwhile', async () => {
    let finish!: () => void
    vi.mocked(setThemeAssignment).mockReturnValueOnce(new Promise<void>(resolve => { finish = resolve }) as never)
    const wrapper = await render()
    await wrapper.findAll<HTMLInputElement>('input[type="checkbox"]')[0]!.setValue(true)
    await wrapper.setProps({ theme: 'other' })
    finish()
    await flushPromises()
    expect(setThemeAssignment).toHaveBeenCalledExactlyOnceWith('login', 'harbour')
    expect(wrapper.findAll('.assign-current')[0]!.text()).toBe('harbour')
  })

  it('shows the saved state and the error when saving fails', async () => {
    vi.mocked(setThemeAssignment).mockRejectedValueOnce(new Error('disk full'))
    const wrapper = await render()
    const box = wrapper.findAll<HTMLInputElement>('input[type="checkbox"]')[0]!
    await box.setValue(true)
    await flushPromises()
    expect(setThemeAssignment).toHaveBeenCalledOnce()
    expect(box.element.checked).toBe(false)
    expect(wrapper.text()).toContain('disk full')
    expect(wrapper.emitted('changed')).toBeUndefined()
  })
})
