import { afterEach, beforeEach, describe, it, expect, vi } from 'vitest'
import { mount, config, enableAutoUnmount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]
import FieldRenderer from './FieldRenderer.vue'
import HeroStyleGallery from './HeroStyleGallery.vue'
import ToggleSwitch from './ui/ToggleSwitch.vue'
import NumberStepper from './ui/NumberStepper.vue'

enableAutoUnmount(afterEach)

// Rendering a field must stay independent of a running backend. Gallery
// fetching is exercised by each gallery's own tests.
beforeEach(() => {
  vi.spyOn(globalThis, 'fetch').mockRejectedValue(new Error('Unexpected network request in FieldRenderer test'))
})
afterEach(() => {
  try { expect(fetch).not.toHaveBeenCalled() }
  finally { vi.restoreAllMocks() }
})

interface FieldDef { name: string; label: string; field_type: string; default?: unknown; options?: string[]; control?: string }

function mountField(field: FieldDef, value: unknown = '') {
  return mount(FieldRenderer, {
    props: { field, value, theme: 'vanilla-base' },
    global: { stubs: { HeroStyleGallery: true } },
  })
}

describe('FieldRenderer', () => {
  it('select renders friendly option labels', () => {
    const w = mountField({ name: 'source', label: 'Content', field_type: 'select', options: ['spaces', 'recent'] }, 'spaces')
    expect(w.html()).toContain('Feature blogs')
    expect(w.html()).toContain('Recent posts')
  })
  it('hero_style passes its selection and theme to the gallery and forwards updates', () => {
    const w = mountField({ name: 'hero_style', label: 'Hero style', field_type: 'hero_style' }, 'focus')
    const gallery = w.findComponent(HeroStyleGallery)
    expect(gallery.props()).toMatchObject({ modelValue: 'focus', theme: 'vanilla-base' })
    gallery.vm.$emit('update:modelValue', 'carousel')
    expect(w.emitted('update')?.[0]).toEqual(['carousel'])
  })
  it('boolean renders a ToggleSwitch and emits on change', () => {
    const w = mountField({ name: 'top_bar', label: 'Top bar', field_type: 'boolean' }, false)
    const toggle = w.findComponent(ToggleSwitch)
    expect(toggle.exists()).toBe(true)
    expect(w.get('[role="switch"]').attributes('aria-label')).toBe('Top bar')
    toggle.vm.$emit('update:modelValue', true)
    expect(w.emitted('update')?.[0]).toEqual([true])
  })
  it('select emits the chosen value', async () => {
    const w = mountField({ name: 'source', label: 'Content', field_type: 'select', options: ['spaces', 'recent'] }, 'spaces')
    await w.find('select').setValue('recent')
    expect(w.emitted('update')?.[0]).toEqual(['recent'])
  })
  it('number renders a NumberStepper seeded with the field default', () => {
    const w = mountField({ name: 'count', label: 'Max spaces to show', field_type: 'number', default: 6 })
    const stepper = w.findComponent(NumberStepper)
    expect(stepper.exists()).toBe(true)
    expect(stepper.props('placeholder')).toBe(6)
    expect(stepper.props('modelValue')).toBeNull()
  })
  it('select with control=segmented renders a segmented control and emits picks', async () => {
    const w = mountField(
      { name: 'sidebar_bg', label: 'Sidebar backdrop', field_type: 'select', options: ['transparent', 'solid'], control: 'segmented' },
      'transparent',
    )
    expect(w.find('.seg').exists()).toBe(true)
    expect(w.find('select').exists()).toBe(false)
    await w.findAll('.seg button').at(1)!.trigger('click')
    expect(w.emitted('update')?.[0]).toEqual(['solid'])
  })

  it('image field browses the media library and emits the project-relative path', async () => {
    const stub = { name: 'MediaPickerModal', template: '<div data-testid="media-picker-stub" />', emits: ['select', 'close'] }
    const w = mount(FieldRenderer, {
      props: { field: { name: 'hero_image', label: 'Image', field_type: 'image' }, value: '', theme: 'vanilla-base' },
      global: { stubs: { MediaPickerModal: stub } },
    })
    expect(w.find('[data-testid="media-picker-stub"]').exists()).toBe(false)
    await w.find('[data-testid="image-field-browse"]').trigger('click')
    const picker = w.findComponent({ name: 'MediaPickerModal' })
    expect(picker.exists()).toBe(true)
    picker.vm.$emit('select', '/media/mascot.png')
    await w.vm.$nextTick()
    // The hero template renders src="/media/{value}", so the stored value must
    // be the media-relative path - storing "media/mascot.png" double-prefixed
    // the src into /media/media/... and the mascot 404'd invisibly.
    expect(w.emitted('update')?.[0]).toEqual(['mascot.png'])
  })

  it('image field with a value shows the thumbnail and clear emits empty', async () => {
    const w = mountField({ name: 'hero_image', label: 'Image', field_type: 'image' }, 'media/mascot.png')
    expect(w.find('[data-testid="image-field-thumb"] img').attributes('src')).toBe('/media/mascot.png')
    await w.find('[data-testid="image-field-clear"]').trigger('click')
    expect(w.emitted('update')?.[0]).toEqual([''])
  })

  it('image field shows the thumbnail of a file chosen from the library', () => {
    const w = mountField({ name: 'hero_image', label: 'Image', field_type: 'image' }, 'mascot.png')
    expect(w.find('[data-testid="image-field-thumb"] img').attributes('src')).toBe('/media/mascot.png')
  })

  it('number emits the stepped value, and empty string when reset to inherit', () => {
    // '' routes through setNumberField's delete branch — the override is removed
    // and the engine default applies again.
    const w = mountField({ name: 'count', label: 'Max spaces to show', field_type: 'number', default: 6 }, 8)
    const stepper = w.findComponent(NumberStepper)
    stepper.vm.$emit('update:modelValue', 9)
    expect(w.emitted('update')?.[0]).toEqual([9])
    stepper.vm.$emit('update:modelValue', null)
    expect(w.emitted('update')?.[1]).toEqual([''])
  })
})
