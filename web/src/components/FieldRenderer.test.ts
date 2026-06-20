import { describe, it, expect } from 'vitest'
import { mount, config } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]
import FieldRenderer from './FieldRenderer.vue'
import HeroStyleGallery from './HeroStyleGallery.vue'
import ToggleSwitch from './ui/ToggleSwitch.vue'

interface FieldDef { name: string; label: string; field_type: string; default?: unknown; options?: string[] }

function mountField(field: FieldDef, value: unknown = '') {
  return mount(FieldRenderer, { props: { field, value, theme: 'vanilla-base' } })
}

describe('FieldRenderer', () => {
  it('select renders friendly option labels', () => {
    const w = mountField({ name: 'source', label: 'Content', field_type: 'select', options: ['spaces', 'recent'] }, 'spaces')
    expect(w.html()).toContain('Feature blogs')
    expect(w.html()).toContain('Recent posts')
  })
  it('hero_style renders the gallery', () => {
    const w = mountField({ name: 'hero_style', label: 'Hero style', field_type: 'hero_style' }, 'focus')
    expect(w.findComponent(HeroStyleGallery).exists()).toBe(true)
  })
  it('boolean renders a ToggleSwitch and emits on change', () => {
    const w = mountField({ name: 'top_bar', label: 'Top bar', field_type: 'boolean' }, false)
    const toggle = w.findComponent(ToggleSwitch)
    expect(toggle.exists()).toBe(true)
    toggle.vm.$emit('update:modelValue', true)
    expect(w.emitted('update')?.[0]).toEqual([true])
  })
  it('select emits the chosen value', async () => {
    const w = mountField({ name: 'source', label: 'Content', field_type: 'select', options: ['spaces', 'recent'] }, 'spaces')
    await w.find('select').setValue('recent')
    expect(w.emitted('update')?.[0]).toEqual(['recent'])
  })
})
