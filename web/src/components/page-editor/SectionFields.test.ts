import { describe, expect, it, vi } from 'vitest'
import { computed } from 'vue'
import { mount, RouterLinkStub } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import MediaPickerModal from '@/components/MediaPickerModal.vue'
import SectionFields from './SectionFields.vue'
import PostsSectionBody from '@/kanri/panels/PostsSectionBody.vue'
import type { PostEntry } from '@/api/types'
import type { PageSection } from '@/api/page-editor'
import { destinationOwner } from '@/components/navigation/destination-context'

vi.mock('@/api/space-navigation', () => ({
  getDestinationSections: vi.fn().mockResolvedValue([]),
  searchDestinations: vi.fn().mockResolvedValue({ items: [], next_cursor: null }),
}))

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

describe('hero button link', () => {
  const band = { full_bleed: false, background_color: '', background_image: '', sticky: false, sticky_height: '' }
  const hero = (values: Record<string, unknown>) => ({
    id: 'hero', style: '', reveal: 'none', band, name: 'Hero', type: 'hero', title: 'Game', body: '', hero_image: '', cta_text: '', cta_url: '',
    layout: 'split', layers: [], buttons: [], css: '', css_enabled: false, script: null, script_enabled: false, ...values,
  }) as unknown as PageSection
  const definition = { name: 'hero', label: 'Hero', fields: [
    { name: 'cta_text', label: 'Button label', field_type: 'text', default: '' },
    { name: 'cta_url', label: 'Button URL', field_type: 'text', default: '' },
  ] }
  function render(section: PageSection) {
    return mount(SectionFields, { props: { section, definition, posts: [], spaces: [], theme: 'vanilla-base' }, global: {
      plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })],
      provide: { [destinationOwner as symbol]: computed(() => 'example') },
      stubs: { RouterLink: RouterLinkStub, MediaPickerModal: true },
    } })
  }

  it('shows an error when the hero button has a label and no link, until a link is entered', async () => {
    const wrapper = render(hero({ cta_text: 'Buy now' }))
    try {
      expect(wrapper.findAll('[role="alert"]').map(error => error.text())).toEqual(['Enter a link for this button'])
      await wrapper.setProps({ section: hero({ cta_text: 'Buy now', cta_target: { kind: 'url', url: 'https://example.com/buy' } }) })
      expect(wrapper.find('[role="alert"]').exists()).toBe(false)
    } finally { wrapper.unmount() }
  })
})

describe('optional number fields', () => {
  const base = { id: 's', style: '', reveal: 'none', band: { full_bleed: false, background_color: '', background_image: '', sticky: false, sticky_height: '' }, name: 'S', css: '', css_enabled: false, script: null, script_enabled: false }
  const global = { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })] }
  const spacesDefinition = { name: 'spaces', label: 'Spaces', fields: [{ name: 'count', label: 'Number of spaces', field_type: 'number', default: 6, optional: true }] }
  const mountSpaces = (extra: Record<string, unknown>) => mount(SectionFields, { props: {
    section: { ...base, type: 'spaces', ...extra } as unknown as PageSection,
    definition: spacesDefinition as never, posts: [], spaces: [], theme: 'vanilla-base',
  }, global })

  it('shows an unset count as empty with the All placeholder', () => {
    const wrapper = mountSpaces({ count: null })
    const input = wrapper.find('input[type="number"]')
    expect((input.element as HTMLInputElement).value).toBe('')
    expect(input.attributes('placeholder')).toBe('All')
    wrapper.unmount()
  })
  it('shows a stored count and the default for an absent key', () => {
    const stored = mountSpaces({ count: 4 })
    expect((stored.find('input[type="number"]').element as HTMLInputElement).value).toBe('4')
    stored.unmount()
    const absent = mountSpaces({})
    expect((absent.find('input[type="number"]').element as HTMLInputElement).value).toBe('6')
    absent.unmount()
  })
  it('stores null when cleared and a number when typed', async () => {
    const wrapper = mountSpaces({ count: 4 })
    const input = wrapper.find('input[type="number"]')
    await input.setValue('')
    expect(wrapper.emitted('update')!.at(-1)![0]).toEqual({ count: null })
    await input.setValue('12')
    expect(wrapper.emitted('update')!.at(-1)![0]).toEqual({ count: 12 })
    wrapper.unmount()
  })
  it('keeps clearing a required number field at 0', async () => {
    const wrapper = mount(SectionFields, { props: {
      section: { ...base, type: 'carousel', interval: 5000, slides: [] } as unknown as PageSection,
      definition: { name: 'carousel', label: 'Carousel', fields: [{ name: 'interval', label: 'Interval', field_type: 'number', default: 5000 }] } as never,
      posts: [], spaces: [], theme: 'vanilla-base',
    }, global })
    const input = wrapper.find('input[type="number"]')
    expect(input.attributes('placeholder')).toBeUndefined()
    await input.setValue('')
    expect(wrapper.emitted('update')!.at(-1)![0]).toEqual({ interval: 0 })
    wrapper.unmount()
  })
})

describe('image upload space', () => {
  const base = { id: 's', style: '', reveal: 'none', band: { full_bleed: false, background_color: '', background_image: '', sticky: false, sticky_height: '' }, name: 'S', css: '', css_enabled: false, script: null, script_enabled: false }
  const imageField = (name: string) => ({ name, label: 'Image', field_type: 'image', default: '' })
  const hero = { type: 'hero', title: '', body: '', hero_image: '', cta_text: '', cta_url: '', layout: 'split', layers: [], buttons: [] }
  const buttons = { type: 'buttons', items: [{ id: 'b', label: '', url: '', image: '', target: null }] }

  it.each([
    ['hero background', hero, [imageField('hero_image')], '.hero-background button'],
    ['section background', { type: 'text', title: '', body: '' }, [], '.background-image button'],
    ['collection item', buttons, [], '.collection-item .media-field button'],
    ['image field', { type: 'text', title: '', body: '', picture: '' }, [imageField('picture')], '.media-field button'],
  ])('stores an upload for a %s in the space of the page', async (_, values, fields, button) => {
    for (const defaultSpace of ['vault', undefined]) {
      const wrapper = mount(SectionFields, { props: {
        section: { ...base, ...values } as unknown as PageSection,
        definition: { name: values.type, label: 'S', fields } as never,
        posts: [], spaces: [], theme: 'vanilla-base', defaultSpace,
      }, global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })], stubs: { MediaPickerModal: true } } })
      await wrapper.get(button).trigger('click')
      expect(wrapper.getComponent(MediaPickerModal).props('uploadSpace')).toBe(defaultSpace)
      wrapper.unmount()
    }
  })
})
