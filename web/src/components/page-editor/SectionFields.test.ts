import { describe, expect, it } from 'vitest'
import { mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import SectionFields from './SectionFields.vue'
import PostsSectionBody from '@/kanri/panels/PostsSectionBody.vue'
import type { PostEntry } from '@/api/types'

describe('authored posts section controls', () => {
  it('offers byline filtering and keeps a saved value missing from the post pool', async () => {
    const wrapper = mount(SectionFields, { props: {
      section: { id: 'blog', style: '', reveal: 'none', band: { full_bleed: false, background_color: '', background_image: '', sticky: false, sticky_height: '' }, name: 'Blog', type: 'posts', pagination: true, title: '', source: 'recent', space: null, count: 13, slugs: [], presentation: { kind: 'cards', layout: 'cards' }, allocation: 'independent', css: '', css_enabled: false, script: null, script_enabled: false },
      bylines: [{ space: 'news', name: 'ZUN' }], posts: [{ slug: 'a', title: 'A', date: '2026-01-01', tags: [], byline: 'ZUN', draft: false, content_type: 'post', visibility: 'public', sticky: false, space: 'news', category: 'official' }] satisfies PostEntry[], spaces: [], theme: 'vanilla-base',
    }, global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })], stubs: { PostsSectionBody: { template: '<div><slot name="recent-filters" /></div>' } } } })
    const field = wrapper.findAll('label').find(label => label.text().startsWith('Byline'))!
    expect(field).toBeDefined()
    await field.find('select').setValue('ZUN')
    expect(wrapper.emitted('update')!.at(-1)![0]).toEqual({ byline: 'ZUN' })
    const section = wrapper.props('section')
    if (section.type !== 'posts') throw new Error('Expected posts fixture')
    await wrapper.setProps({ section: { ...section, byline: 'ZUN' }, posts: [], bylines: [] })
    expect(field.find('select').element.value).toBe('ZUN')
    await field.find('select').setValue('')
    expect(wrapper.emitted('update')!.at(-1)![0]).toEqual({ byline: null })
    wrapper.unmount()
  })
  it('clears deleted Portal rule fields instead of merging old filters back', async () => {
    const wrapper = mount(SectionFields, { props: {
      section: { id: 'posts-1', style: '', reveal: 'none', band: { full_bleed: false, background_color: '', background_image: '', sticky: false, sticky_height: '' }, name: 'News', type: 'posts', pagination: false, title: '', source: 'recent', space: 'example', count: 15, slugs: [], presentation: { kind: 'cards', layout: 'cards' }, allocation: 'independent', css: '', css_enabled: false, script: null, script_enabled: false },
      posts: [], spaces: [], theme: 'vanilla-base',
    }, global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })], stubs: { PostsSectionBody: true } } })
    wrapper.findComponent(PostsSectionBody).vm.$emit('update:modelValue', { type: 'posts', source: 'recent' })
    expect(wrapper.emitted('update')!.at(-1)![0]).toEqual({ type: 'posts', source: 'recent', space: null, count: 6, presentation: { kind: 'cards', layout: 'cards' } })
    wrapper.unmount()
  })
})

describe('formatted section content', () => {
  it('offers visual editing instead of requiring HTML for text sections', () => {
    const wrapper = mount(SectionFields, { props: {
      section: { id: 'about', style: '', reveal: 'none', band: { full_bleed: false, background_color: '', background_image: '', sticky: false, sticky_height: '' }, name: 'About', type: 'text', title: 'About', body: '<p>A <strong>formatted</strong> paragraph.</p>', css: '', css_enabled: false, script: null, script_enabled: false },
      definition: { name: 'text', label: 'Text', fields: [{ name: 'body', label: 'Content (HTML)', field_type: 'textarea', default: '' }] },
      posts: [], spaces: [], theme: 'vanilla-base',
    }, global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })] } })
    expect(wrapper.findAll('button').map(button => button.text())).toContain('Edit content')
    expect(wrapper.find('label.field > textarea').exists()).toBe(false)
    expect(wrapper.text()).toContain('formatted')
    expect(wrapper.emitted('update')).toBeUndefined()
    wrapper.unmount()
  })
})
