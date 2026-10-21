import { afterEach, describe, expect, it, vi } from 'vitest'
import { flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import type { PageFull } from '@/api/types'
import LegacyPageEditor from './LegacyPageEditor.vue'

const api = vi.hoisted(() => ({ getPage: vi.fn(), updatePage: vi.fn(), triggerBuild: vi.fn() }))
vi.mock('@/api/client', () => api)
vi.mock('vue-router', () => ({ useRoute: () => ({ params: { slug: 'contact' } }) }))

// One block of every type, so the chrome of each block body is rendered.
const blocks = [
  { type: 'text', heading: 'Welcome', body: '<p>Hello</p>' },
  { type: 'image', src: 'photo.jpg', alt: 'Photo', caption: '', width: '' },
  { type: 'links', items: [{ label: 'Mail', url: 'mailto:hello@example.com', icon: '' }] },
  { type: 'spacer', size: 'md' },
  { type: 'embed', html: '<iframe></iframe>' },
]

function page(): PageFull {
  return {
    id: 1, slug: 'contact', title: 'Contact', mode: 'block', layout: 'default',
    in_nav: true, nav_order: 1, created_at: 0, updated_at: 0, body: JSON.stringify(blocks),
  }
}

async function render() {
  api.getPage.mockResolvedValue(page())
  const wrapper = mount(LegacyPageEditor, {
    global: {
      plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })],
      stubs: { RouterLink: { template: '<a><slot /></a>' } },
    },
  })
  await flushPromises()
  return wrapper
}

// A fixed white or black colour utility (`text-white/40`, `border-white/10`,
// `bg-white/3`, `hover:text-white/70`, ...) ignores the admin colour scheme:
// on the light admin surface it draws white on near-white.
const FIXED_COLOUR = /(^|:)(text|bg|border|ring|divide)-(white|black)(\/\d+)?$/

afterEach(() => { vi.clearAllMocks() })

describe('block page editor', () => {
  it('colours its chrome with admin tokens so both colour schemes are readable', async () => {
    const wrapper = await render()
    try {
      // Sanity: the page loaded, with every block and the nav-order field shown.
      expect(wrapper.get('input[placeholder="Page title"]').element).toHaveProperty('value', 'Contact')
      expect(wrapper.findAll('input[type="radio"]')).toHaveLength(3)
      expect(wrapper.find('input[type="number"]').exists()).toBe(true)

      const fixed = wrapper.findAll('*').flatMap(el =>
        el.classes().filter(c => FIXED_COLOUR.test(c)).map(c => `<${el.element.tagName.toLowerCase()}> ${c}`))
      expect(fixed).toEqual([])
    } finally {
      wrapper.unmount()
    }
  })
})
