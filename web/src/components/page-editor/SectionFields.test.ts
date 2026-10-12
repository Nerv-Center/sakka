import { describe, expect, it } from 'vitest'
import { mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import SectionFields from './SectionFields.vue'
import PostsSectionBody from '@/kanri/panels/PostsSectionBody.vue'

describe('authored posts section controls', () => {
  it('clears deleted Portal rule fields instead of merging old filters back', async () => {
    const wrapper = mount(SectionFields, { props: {
      section: { id: 'posts-1', name: 'News', type: 'posts', title: '', source: 'recent', space: 'example', count: 15, slugs: [], layout: 'cards', css: '', css_enabled: false, script: null, script_enabled: false },
      posts: [], spaces: [], theme: 'vanilla-base',
    }, global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })], stubs: { PostsSectionBody: true } } })
    wrapper.findComponent(PostsSectionBody).vm.$emit('update:modelValue', { type: 'posts', source: 'recent' })
    expect(wrapper.emitted('update')!.at(-1)![0]).toEqual({ type: 'posts', source: 'recent', space: null, count: 6 })
    wrapper.unmount()
  })
})
