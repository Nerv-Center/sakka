import { describe, expect, it, vi } from 'vitest'
import { computed } from 'vue'
import { flushPromises, mount, RouterLinkStub } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import { destinationOwner } from '@/components/navigation/destination-context'
import MediaPickerModal from '@/components/MediaPickerModal.vue'
import { getMediaMetadata } from '@/api/media-metadata'
import SectionCollection from './SectionCollection.vue'

vi.mock('@/api/space-navigation', () => ({
  getDestinationSections: vi.fn().mockResolvedValue([]),
  searchDestinations: vi.fn().mockResolvedValue({ items: [], next_cursor: null }),
}))
vi.mock('@/api/media-metadata', () => ({ getMediaMetadata: vi.fn().mockResolvedValue({ can_edit: true }) }))

const MISSING = 'Enter a link for this button'
const button = (values: Record<string, unknown>) => ({ id: 'buttons-1', label: '', url: '', image: '', target: null, ...values })

// `null` mounts without a destination owner; `{ space: undefined }` provides an
// owner with no space, as a page editor does for a site page.
function render(items: Record<string, unknown>[], owner: { space: string | undefined } | null = { space: 'example' }) {
  return mount(SectionCollection, {
    props: { kind: 'buttons', items },
    global: {
      plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })],
      provide: owner === null ? {} : { [destinationOwner as symbol]: computed(() => owner.space) },
      stubs: { RouterLink: RouterLinkStub, MediaPickerModal: true },
    },
  })
}

const errors = (wrapper: ReturnType<typeof render>) => wrapper.findAll('[role="alert"]').map(error => error.text())

describe('button link field', () => {
  it('shows an error on a button with a label and no link, until a link is entered', async () => {
    const wrapper = render([button({ label: 'Buy now' })])
    try {
      expect(errors(wrapper)).toEqual([MISSING])
      await wrapper.setProps({ items: [button({ label: 'Buy now', target: { kind: 'url', url: 'https://example.com/buy' } })] })
      expect(errors(wrapper)).toEqual([])
    } finally { wrapper.unmount() }
  })

  it('accepts a button with an older plain URL', () => {
    const wrapper = render([button({ label: 'Steam', url: 'https://store.example.com' })])
    try {
      expect(errors(wrapper)).toEqual([])
    } finally { wrapper.unmount() }
  })

  it('does not flag a new button with no label yet', () => {
    const wrapper = render([button({})])
    try {
      expect(errors(wrapper)).toEqual([])
    } finally { wrapper.unmount() }
  })

  it('marks only the button that is missing its link', () => {
    const wrapper = render([button({ id: 'a', label: 'Buy now', url: '/buy' }), button({ id: 'b', label: 'Steam' })])
    try {
      const items = wrapper.findAll('.collection-item')
      expect(items[0]!.find('[role="alert"]').exists()).toBe(false)
      expect(items[1]!.get('[role="alert"]').text()).toBe(MISSING)
    } finally { wrapper.unmount() }
  })

  it('shows the error on the plain URL field outside a page editor', async () => {
    const wrapper = render([button({ label: 'Buy now' })], null)
    try {
      expect(errors(wrapper)).toEqual([MISSING])
      await wrapper.setProps({ items: [button({ label: 'Buy now', url: '/buy' })] })
      expect(errors(wrapper)).toEqual([])
    } finally { wrapper.unmount() }
  })

  it.each([null, { space: undefined }])('keeps the error out of the plain URL field label and describes the field with it (owner %o)', owner => {
    const wrapper = render([button({ label: 'Buy now' })], owner)
    try {
      const label = wrapper.findAll('label.field').find(field => field.text().startsWith('URL'))!
      expect(label.text()).toBe('URL')
      const input = label.get('input')
      const error = wrapper.get('[role="alert"]')
      expect(input.attributes('aria-invalid')).toBe('true')
      expect(input.attributes('aria-describedby')).toBe(error.attributes('id'))
    } finally { wrapper.unmount() }
  })
})

type Kind = 'images' | 'slides' | 'layers'
function renderKind(kind: Kind, items: Record<string, unknown>[]) {
  return mount(SectionCollection, {
    props: { kind, items },
    global: {
      plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })],
      provide: { [destinationOwner as symbol]: computed(() => 'example') },
      stubs: { RouterLink: RouterLinkStub, MediaPickerModal: true },
    },
  })
}
const DETAILS = { alt: 'A grey cat asleep', caption: 'Mochi, 2025' }
/** Opens the picker from the item's first Choose image button and picks `url` with `details`. */
async function pickImage(wrapper: ReturnType<typeof renderKind>, url: string, details: typeof DETAILS | null = DETAILS) {
  await wrapper.findAll('button').find(button => button.text() === 'Choose image')!.trigger('click')
  wrapper.getComponent(MediaPickerModal).vm.$emit('select', url, details)
  await flushPromises()
}
const lastUpdate = (wrapper: ReturnType<typeof renderKind>) => (wrapper.emitted('update')!.at(-1) as [Record<string, unknown>[]])[0]
const altField = (wrapper: ReturnType<typeof renderKind>) => wrapper.get('.alt-field input[type="text"]')
const decorativeBox = (wrapper: ReturnType<typeof renderKind>) => wrapper.findAll('label').find(label => label.text() === 'Decorative image')!.get('input[type="checkbox"]')

describe('image alt text and caption', () => {
  it('gallery_insert_copies_alt_and_caption', async () => {
    const wrapper = renderKind('images', [{ id: 'images-1', src: '', alt: '', caption: '', url: '' }])
    try {
      await pickImage(wrapper, '/media/blog/cat.png')
      expect(lastUpdate(wrapper)).toEqual([{ id: 'images-1', src: 'blog/cat.png', alt: DETAILS.alt, caption: DETAILS.caption, url: '' }])
    } finally { wrapper.unmount() }
  })

  it('replacing_an_image_keeps_its_text_when_the_read_fails', async () => {
    const item = { id: 'images-1', src: 'blog/old.png', alt: 'Typed text', caption: 'Kept', url: '' }
    const wrapper = renderKind('images', [item])
    try {
      await pickImage(wrapper, '/media/blog/cat.png', null)
      expect(lastUpdate(wrapper)).toEqual([{ ...item, src: 'blog/cat.png' }])
    } finally { wrapper.unmount() }
  })

  it('a new image gets no alt text or caption when the read fails', async () => {
    const wrapper = renderKind('images', [{ id: 'images-1', src: '', alt: '', caption: '', url: '' }])
    try {
      await pickImage(wrapper, '/media/blog/cat.png', null)
      expect(lastUpdate(wrapper)).toEqual([{ id: 'images-1', src: 'blog/cat.png', alt: '', caption: '', url: '' }])
    } finally { wrapper.unmount() }
  })

  it('copies only the alt text into a slide and a hero layer', async () => {
    const cases: [Kind, Record<string, unknown>][] = [
      ['slides', { id: 'slides-1', title: '', heading_image: '', image: '', mobile_image: '', alt: '', thumbnail: '', body: '', url: '', label: '', details: [] }],
      ['layers', { id: 'layers-1', src: '', mobile_src: '', alt: '', placement: 'foreground' }],
    ]
    for (const [kind, item] of cases) {
      const wrapper = renderKind(kind, [item])
      try {
        // The slide's first image button is its heading image; its main image is the second.
        const buttons = wrapper.findAll('button').filter(button => button.text() === 'Choose image')
        await buttons[kind === 'slides' ? 1 : 0]!.trigger('click')
        wrapper.getComponent(MediaPickerModal).vm.$emit('select', '/media/blog/cat.png', DETAILS)
        await flushPromises()
        const field = kind === 'slides' ? 'image' : 'src'
        expect(lastUpdate(wrapper)).toEqual([{ ...item, [field]: 'blog/cat.png', alt: DETAILS.alt }])
      } finally { wrapper.unmount() }
    }
  })

  it('copies nothing when a secondary image is chosen', async () => {
    const item = { id: 'layers-1', src: 'blog/a.png', mobile_src: '', alt: 'Own text', placement: 'foreground' }
    const wrapper = renderKind('layers', [item])
    try {
      const buttons = wrapper.findAll('button').filter(button => button.text() === 'Choose image')
      await buttons[1]!.trigger('click')
      wrapper.getComponent(MediaPickerModal).vm.$emit('select', '/media/blog/small.png', DETAILS)
      await flushPromises()
      expect(lastUpdate(wrapper)).toEqual([{ ...item, mobile_src: 'blog/small.png' }])
    } finally { wrapper.unmount() }
  })

  it('decorative_checkbox_clears_and_disables_alt', async () => {
    const item = { id: 'images-1', src: 'blog/cat.png', alt: 'Typed text', caption: 'Kept', url: '' }
    const wrapper = renderKind('images', [item])
    try {
      expect(altField(wrapper).attributes('disabled')).toBeUndefined()
      await decorativeBox(wrapper).setValue(true)
      const checked = lastUpdate(wrapper)
      expect(checked).toEqual([{ ...item, alt: '', alt_decorative: true }])
      await wrapper.setProps({ items: checked })
      expect(altField(wrapper).attributes('disabled')).toBeDefined()
      expect((altField(wrapper).element as HTMLInputElement).value).toBe('')
      expect((decorativeBox(wrapper).element as HTMLInputElement).checked).toBe(true)
      await decorativeBox(wrapper).setValue(false)
      const unchecked = lastUpdate(wrapper)
      expect(unchecked).toEqual([{ ...item, alt: '' }])
      await wrapper.setProps({ items: unchecked })
      expect(altField(wrapper).attributes('disabled')).toBeUndefined()
    } finally { wrapper.unmount() }
  })

  it('shows the library alt text as the placeholder of an empty alt field', async () => {
    vi.mocked(getMediaMetadata).mockResolvedValueOnce({ alt_text: 'From the library', can_edit: true })
    const wrapper = renderKind('images', [{ id: 'images-1', src: 'blog/placeholder.png', alt: '', caption: '', url: '' }])
    try {
      await flushPromises()
      expect(getMediaMetadata).toHaveBeenCalledWith('blog/placeholder.png')
      expect(altField(wrapper).attributes('placeholder')).toBe('From the library')
      // The caption field gets no placeholder and no checkbox.
      const caption = wrapper.findAll('label.field').find(label => label.text().startsWith('Caption'))!
      expect(caption.get('input').attributes('placeholder')).toBeUndefined()
      expect(caption.find('input[type="checkbox"]').exists()).toBe(false)
    } finally { wrapper.unmount() }
  })
})
