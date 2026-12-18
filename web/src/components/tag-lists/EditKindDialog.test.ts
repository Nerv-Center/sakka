import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { config, enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import base from '@/i18n/locales/en.json'
import tagLists from '@/i18n/locales/tag-lists.en.json'
import * as api from '@/api/tag-lists'
import { HttpError } from '@/api/http-error'
import { fakeUseDialog } from '../../../test/fake-use-dialog'
import EditKindDialog from './EditKindDialog.vue'

config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en: { ...base, tagLists } } })]

vi.mock('@/api/tag-lists')
const mood = vi.hoisted(() => ({ useDialog: vi.fn() }))
vi.mock('mood-web/vue', async importOriginal => ({ ...await importOriginal<typeof import('mood-web/vue')>(), ...mood }))

enableAutoUnmount(afterEach)

const ANIMAL = { id: 3, key: 'animal', name: 'Animal', hue: 'green', cardinality: 'many', sort: 1, tags: 14 }

function mountDialog(kind: typeof ANIMAL | null = ANIMAL) {
  return mount(EditKindDialog, { props: { space: null, list: 7, kind }, global: { stubs: { Teleport: true } }, attachTo: document.body })
}

beforeEach(() => {
  vi.resetAllMocks()
  mood.useDialog.mockImplementation(fakeUseDialog(vi.fn()))
})

describe('EditKindDialog', () => {
  it('swatch_sets_hue', async () => {
    vi.mocked(api.updateKind).mockResolvedValue(undefined)
    const wrapper = mountDialog()
    const swatches = wrapper.findAll('[role="radio"]')
    expect(swatches).toHaveLength(8)
    expect(wrapper.get('[role="radio"][aria-checked="true"]').attributes('aria-label')).toBe('Green')
    await wrapper.get('[role="radio"][aria-label="Teal"]').trigger('click')
    expect(wrapper.get('[role="radio"][aria-checked="true"]').attributes('aria-label')).toBe('Teal')
    expect(wrapper.findAll('[data-testid="kind-preview"] [data-hue="teal"]')).toHaveLength(2)
    await wrapper.get('[data-testid="kind-save"]').trigger('click')
    await flushPromises()
    expect(api.updateKind).toHaveBeenCalledWith(null, 7, 3, { hue: 'teal' })
    expect(wrapper.emitted('saved')).toHaveLength(1)
  })

  it('creates a kind with a name and a cardinality and no colour', async () => {
    vi.mocked(api.createKind).mockResolvedValue({ id: 9 })
    const wrapper = mountDialog(null)
    expect(wrapper.find('[role="radio"]').exists()).toBe(false)
    await wrapper.get('input').setValue('Place')
    await wrapper.get('[data-testid="kind-save"]').trigger('click')
    await flushPromises()
    expect(api.createKind).toHaveBeenCalledWith(null, 7, { name: 'Place', cardinality: 'many' })
    expect(wrapper.emitted('saved')).toHaveLength(1)
  })

  it('shows the error text of a refused save and stays open', async () => {
    vi.mocked(api.updateKind).mockRejectedValue(new HttpError('2 media items carry several of its tags', 409))
    const wrapper = mountDialog()
    await wrapper.get('[role="radio"][aria-label="Red"]').trigger('click')
    await wrapper.get('[data-testid="kind-save"]').trigger('click')
    await flushPromises()
    expect(wrapper.text()).toContain('Kind not saved: 2 media items carry several of its tags')
    expect(wrapper.emitted('saved')).toBeUndefined()
  })

  it('shows a refused colour change in the banner, not under the name', async () => {
    vi.mocked(api.updateKind).mockRejectedValue(new HttpError('2 media items carry several of its tags', 409))
    const wrapper = mountDialog()
    await wrapper.get('[role="radio"][aria-label="Red"]').trigger('click')
    await wrapper.get('[data-testid="kind-save"]').trigger('click')
    await flushPromises()
    expect(wrapper.find('[role="alert"]').exists()).toBe(false)
    expect(wrapper.find('.error-banner-dismiss').exists()).toBe(true)
  })

  it('shows a refused new name under the name and focuses it', async () => {
    vi.mocked(api.updateKind).mockRejectedValue(new HttpError('"Bird" already exists in this list', 409))
    const wrapper = mountDialog()
    await wrapper.get('input').setValue('Bird')
    await wrapper.get('[data-testid="kind-save"]').trigger('click')
    await flushPromises()
    expect(wrapper.get('[role="alert"]').text()).toBe('Kind not saved: "Bird" already exists in this list')
    expect(wrapper.find('.error-banner-dismiss').exists()).toBe(false)
    expect(document.activeElement).toBe(wrapper.get('input').element)
  })
})
