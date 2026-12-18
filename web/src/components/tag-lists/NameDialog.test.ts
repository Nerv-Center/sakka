import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { config, enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import base from '@/i18n/locales/en.json'
import tagLists from '@/i18n/locales/tag-lists.en.json'
import { HttpError } from '@/api/http-error'
import { fakeUseDialog } from '../../../test/fake-use-dialog'

import NameDialog from './NameDialog.vue'

config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en: { ...base, tagLists } } })]

vi.mock('@/api/tag-lists')
const mood = vi.hoisted(() => ({ useDialog: vi.fn() }))
vi.mock('mood-web/vue', async importOriginal => ({ ...await importOriginal<typeof import('mood-web/vue')>(), ...mood }))

enableAutoUnmount(afterEach)
beforeEach(() => {
  vi.resetAllMocks()
  mood.useDialog.mockImplementation(fakeUseDialog(vi.fn()))
})

function mountDialog(run: (name: string) => Promise<void>, initialName?: string) {
  return mount(NameDialog, {
    props: { title: 'Rename list', confirmLabel: 'Save', initialName, run },
    global: { stubs: { Teleport: true } }, attachTo: document.body,
  })
}

describe('NameDialog', () => {
  it('runs with the trimmed name and reports done', async () => {
    const run = vi.fn().mockResolvedValue(undefined)
    const wrapper = mountDialog(run, 'Subjects')
    await wrapper.get('input').setValue('  Subjects and places ')
    await wrapper.get('[data-testid="name-save"]').trigger('click')
    await flushPromises()
    expect(run).toHaveBeenCalledWith('Subjects and places')
    expect(wrapper.emitted('done')).toEqual([[undefined]])
  })

  it('passes what run returns on with done', async () => {
    const wrapper = mountDialog(vi.fn().mockResolvedValue(42))
    await wrapper.get('input').setValue('Colours')
    await wrapper.get('[data-testid="name-save"]').trigger('click')
    await flushPromises()
    expect(wrapper.emitted('done')).toEqual([[42]])
  })

  it('keeps the dialog open and shows the text of a refusal', async () => {
    const wrapper = mountDialog(vi.fn().mockRejectedValue(new HttpError('"Places" already exists in this list', 409)))
    await wrapper.get('input').setValue('Places')
    await wrapper.get('[data-testid="name-save"]').trigger('click')
    await flushPromises()
    const alert = wrapper.get('[role="alert"]')
    expect(alert.text()).toBe('Not saved: "Places" already exists in this list')
    expect(wrapper.get('input').element.closest('div')!.contains(alert.element)).toBe(true)
    expect(wrapper.find('.error-banner-dismiss').exists()).toBe(false)
    expect(wrapper.emitted('done')).toBeUndefined()
  })

  it('does not save an empty name', () => {
    const wrapper = mountDialog(vi.fn())
    expect(wrapper.get('[data-testid="name-save"]').attributes('disabled')).toBeDefined()
  })

  it('puts the cursor back in the field after a refused name', async () => {
    const wrapper = mountDialog(vi.fn().mockRejectedValue(new HttpError('"Places" already exists in this list', 409)))
    await wrapper.get('input').setValue('Places')
    await wrapper.get('[data-testid="name-save"]').trigger('click')
    await flushPromises()
    expect(document.activeElement).toBe(wrapper.get('input').element)
  })

  it('shows a refusal that is not about the name in a banner, and names what failed without a reason', async () => {
    const wrapper = mountDialog(vi.fn().mockRejectedValue(new HttpError('', 500)))
    await wrapper.get('input').setValue('Places')
    await wrapper.get('[data-testid="name-save"]').trigger('click')
    await flushPromises()
    expect(wrapper.find('[role="alert"]').exists()).toBe(false)
    expect(wrapper.get('.error-banner-dismiss').element.parentElement!.textContent).toContain('Not saved.')
    expect(wrapper.text()).not.toContain('Tag lists not loaded')
  })
})
