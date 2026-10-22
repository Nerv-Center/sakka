import { describe, expect, it, vi } from 'vitest'
import { computed } from 'vue'
import { mount, RouterLinkStub } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import { destinationOwner } from '@/components/navigation/destination-context'
import SectionCollection from './SectionCollection.vue'

vi.mock('@/api/space-navigation', () => ({
  getDestinationSections: vi.fn().mockResolvedValue([]),
  searchDestinations: vi.fn().mockResolvedValue({ items: [], next_cursor: null }),
}))

const MISSING = 'Enter a link for this button'
const button = (values: Record<string, unknown>) => ({ id: 'buttons-1', label: '', url: '', image: '', target: null, ...values })

function render(items: Record<string, unknown>[], owner: string | undefined = 'example') {
  return mount(SectionCollection, {
    props: { kind: 'buttons', items },
    global: {
      plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })],
      provide: owner === undefined ? {} : { [destinationOwner as symbol]: computed(() => owner) },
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
    const wrapper = render([button({ label: 'Buy now' })], undefined)
    try {
      expect(errors(wrapper)).toEqual([MISSING])
      await wrapper.setProps({ items: [button({ label: 'Buy now', url: '/buy' })] })
      expect(errors(wrapper)).toEqual([])
    } finally { wrapper.unmount() }
  })
})
