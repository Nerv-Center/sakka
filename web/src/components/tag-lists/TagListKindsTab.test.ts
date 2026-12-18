import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { config, enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import base from '@/i18n/locales/en.json'
import tagLists from '@/i18n/locales/tag-lists.en.json'
import * as api from '@/api/tag-lists'
import { fakeUseDialog } from '../../../test/fake-use-dialog'

import TagListKindsTab from './TagListKindsTab.vue'

config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en: { ...base, tagLists } } })]

vi.mock('@/api/tag-lists')
const mood = vi.hoisted(() => ({ useDialog: vi.fn() }))
vi.mock('mood-web/vue', async importOriginal => ({ ...await importOriginal<typeof import('mood-web/vue')>(), ...mood }))

enableAutoUnmount(afterEach)
beforeEach(() => {
  vi.resetAllMocks()
  mood.useDialog.mockImplementation(fakeUseDialog(vi.fn()))
})

const KINDS = [
  { id: 1, key: 'general', name: 'General', hue: 'grey', cardinality: 'many', sort: 0, tags: 356 },
  { id: 2, key: 'time_of_day', name: 'Time of day', hue: 'amber', cardinality: 'one', sort: 1, tags: 4 },
]

function mountTab(builtin = false) {
  return mount(TagListKindsTab, {
    props: { space: null, list: 7, kinds: KINDS, builtin },
    global: { stubs: { Teleport: true } }, attachTo: document.body,
  })
}

describe('TagListKindsTab', () => {
  it('shows each kind with how many of its tags a media item can carry', () => {
    const text = mountTab().text()
    expect(text).toContain('General')
    expect(text).toContain('Any number')
    expect(text).toContain('Time of day')
    expect(text).toContain('One')
  })

  it('opens a kind for editing and reports a saved change', async () => {
    vi.mocked(api.updateKind).mockResolvedValue(undefined)
    const wrapper = mountTab()
    await wrapper.get('button[aria-label="Edit kind Time of day"]').trigger('click')
    expect(wrapper.text()).toContain('Edit kind')
    await wrapper.get('[role="radio"][aria-label="Blue"]').trigger('click')
    await wrapper.get('[data-testid="kind-save"]').trigger('click')
    await flushPromises()
    expect(api.updateKind).toHaveBeenCalledWith(null, 7, 2, { hue: 'blue' })
    expect(wrapper.emitted('changed')).toHaveLength(1)
  })

  it('opens New kind without a colour', async () => {
    const wrapper = mountTab()
    await wrapper.findAll('button').find(b => b.text() === 'New kind')!.trigger('click')
    expect(wrapper.find('[role="radio"]').exists()).toBe(false)
  })

  it('has no New kind and no Edit on a built-in list', () => {
    const wrapper = mountTab(true)
    expect(wrapper.findAll('button').map(b => b.text())).not.toContain('New kind')
    expect(wrapper.find('button[aria-label^="Edit kind"]').exists()).toBe(false)
  })
})
