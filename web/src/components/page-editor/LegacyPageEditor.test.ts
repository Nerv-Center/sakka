import { afterEach, describe, expect, it, vi } from 'vitest'
import { flushPromises, mount } from '@vue/test-utils'
import type { Plugin } from 'vue'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import type { PageFull } from '@/api/types'
import { getMediaMetadata } from '@/api/media-metadata'
import LegacyPageEditor from './LegacyPageEditor.vue'

const api = vi.hoisted(() => ({ getPage: vi.fn(), updatePage: vi.fn(), triggerBuild: vi.fn() }))
vi.mock('@/api/client', () => api)
vi.mock('@/api/media-metadata', () => ({ getMediaMetadata: vi.fn() }))
type Guard = () => boolean | Promise<boolean>
const navigation = vi.hoisted(() => ({ leave: undefined as undefined | (() => boolean | Promise<boolean>), update: undefined as undefined | (() => boolean | Promise<boolean>) }))
vi.mock('vue-router', () => ({
  useRoute: () => ({ params: { slug: 'contact' } }),
  onBeforeRouteLeave: (guard: Guard) => { navigation.leave = guard },
  onBeforeRouteUpdate: (guard: Guard) => { navigation.update = guard },
}))

// One block of every type, so the chrome of each block body is rendered.
const blocks = [
  { type: 'text', heading: 'Welcome', body: '<p>Hello</p>' },
  { type: 'image', src: 'photo.jpg', alt: 'Photo', caption: '', width: '' },
  { type: 'links', items: [{ label: 'Mail', url: 'mailto:hello@example.com', icon: '' }] },
  { type: 'spacer', size: 'md' },
  { type: 'embed', html: '<iframe></iframe>' },
]

function page(overrides: Partial<PageFull> = {}): PageFull {
  return {
    id: 1, slug: 'contact', title: 'Contact', mode: 'block', layout: 'default',
    in_nav: true, nav_order: 1, created_at: 0, updated_at: 0, body: JSON.stringify(blocks),
    ...overrides,
  }
}

async function render(i18n: Plugin = createI18n({ legacy: false, locale: 'en', messages: { en } }), loaded: PageFull = page()) {
  api.getPage.mockResolvedValue(loaded)
  const wrapper = mount(LegacyPageEditor, {
    global: {
      plugins: [i18n],
      stubs: { RouterLink: { props: ['to'], template: '<a :href="String(to)"><slot /></a>' }, teleport: true },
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

describe('a stored body that is not a list', () => {
  it.each(['null', '{}', '"text"', '5'])('opens the editor with no blocks for the body %s', async body => {
    const wrapper = await render(undefined, page({ body }))
    try {
      expect(wrapper.get('input[placeholder="Page title"]').element).toHaveProperty('value', 'Contact')
      expect(wrapper.text()).not.toContain('Could not load page')
      expect(wrapper.findAll('.block-actions')).toHaveLength(0)
      // Switching mode reads the block count; with no blocks it switches without asking.
      await wrapper.get('[data-testid="page-settings"] select').setValue('code')
      expect(wrapper.find('dialog').exists()).toBe(false)
      expect((wrapper.get('[data-testid="page-settings"] select').element as HTMLSelectElement).value).toBe('code')
    } finally {
      wrapper.unmount()
    }
  })
})

/** A test locale, `xx`, that replaces some of the editor's English strings. */
function testLocale(strings: Record<string, string>) {
  const xx = { ...en, pages: { ...en.pages, pageEditorPage: { ...en.pages.pageEditorPage, ...strings } } }
  // The Publish button and status come from the editor's English-only local
  // messages, which `xx` does not replace.
  return createI18n({ legacy: false, locale: 'xx', messages: { en, xx }, missingWarn: false, fallbackWarn: false })
}

describe('block page editor labels', () => {
  it('names the icon-only back link in the active locale', async () => {
    const wrapper = await render(testLocale({ backToPages: 'xx Back to pages' }))
    try {
      expect(wrapper.get('a[href="/pages"]').attributes('aria-label')).toBe('xx Back to pages')
    } finally {
      wrapper.unmount()
    }
  })

  it('names the icon-only block and link buttons in the active locale', async () => {
    const wrapper = await render(testLocale({
      moveBlockUp: 'xx Move block up', moveBlockDown: 'xx Move block down', removeBlock: 'xx Remove block', removeLink: 'xx Remove link',
    }))
    try {
      const names = (selector: string) => wrapper.findAll(selector).map(button => button.attributes('aria-label'))
      expect(names('.block-actions button')).toEqual(blocks.flatMap(() => ['xx Move block up', 'xx Move block down', 'xx Remove block']))
      expect(names('.link-remove')).toEqual(['xx Remove link'])
    } finally {
      wrapper.unmount()
    }
  })

  it('hides the icons of its icon-only controls from assistive technology', async () => {
    const wrapper = await render()
    try {
      const icons = wrapper.findAll('a[href="/pages"] > span, .block-actions button > span, .link-remove > span')
      // The back link, three buttons on each block and the remove button of the one link.
      expect(icons).toHaveLength(1 + blocks.length * 3 + 1)
      expect(icons.filter(icon => icon.attributes('aria-hidden') !== 'true').map(icon => icon.classes().join(' '))).toEqual([])
    } finally {
      wrapper.unmount()
    }
  })
})

describe('block page editor mode switch', () => {
  const english = () => createI18n({ legacy: false, locale: 'en', messages: { en } })
  const modeSelect = (wrapper: Awaited<ReturnType<typeof render>>) => wrapper.get('[data-testid="page-settings"] select')
  const dialog = (wrapper: Awaited<ReturnType<typeof render>>) => wrapper.find('dialog')
  const saveButton = (wrapper: Awaited<ReturnType<typeof render>>) => wrapper.get('button.btn-primary')

  it('asks before switching a page with blocks to code, and Cancel keeps the blocks', async () => {
    const wrapper = await render()
    try {
      await modeSelect(wrapper).setValue('code')
      expect(dialog(wrapper).exists()).toBe(true)
      expect(dialog(wrapper).text()).toContain('Switch to code?')
      expect(dialog(wrapper).text()).toContain("The page's blocks will be removed.")
      expect(wrapper.get('[data-testid="confirm-modal-confirm"]').text()).toBe('Switch to code')
      expect(wrapper.get('[data-testid="confirm-modal-cancel"]').text()).toBe('Cancel')

      await wrapper.get('[data-testid="confirm-modal-cancel"]').trigger('click')
      expect(dialog(wrapper).exists()).toBe(false)
      expect((modeSelect(wrapper).element as HTMLSelectElement).value).toBe('block')
      expect(wrapper.findAll('.block-actions')).toHaveLength(blocks.length)

      api.updatePage.mockResolvedValue(page())
      await saveButton(wrapper).trigger('click')
      await flushPromises()
      expect(api.updatePage).toHaveBeenCalledWith('contact', expect.objectContaining({ mode: 'block', body: blocks }))
    } finally {
      wrapper.unmount()
    }
  })

  it('switches to code after confirming and saves the code mode', async () => {
    const wrapper = await render()
    try {
      await modeSelect(wrapper).setValue('code')
      await wrapper.get('[data-testid="confirm-modal-confirm"]').trigger('click')
      expect(dialog(wrapper).exists()).toBe(false)
      expect(wrapper.find('.block-actions').exists()).toBe(false)
      await wrapper.get('textarea').setValue('<p>Hi</p>')

      api.updatePage.mockResolvedValue(page({ mode: 'code', body: '<p>Hi</p>' }))
      await saveButton(wrapper).trigger('click')
      await flushPromises()
      expect(api.updatePage).toHaveBeenCalledWith('contact', expect.objectContaining({ mode: 'code', body: '<p>Hi</p>' }))
    } finally {
      wrapper.unmount()
    }
  })

  it('asks before switching a page with code to blocks', async () => {
    const wrapper = await render(english(), page({ mode: 'code', body: '<p>Hello</p>' }))
    try {
      await modeSelect(wrapper).setValue('block')
      expect(dialog(wrapper).text()).toContain('Switch to blocks?')
      expect(dialog(wrapper).text()).toContain("The page's code will be removed.")
      expect(wrapper.get('[data-testid="confirm-modal-confirm"]').text()).toBe('Switch to blocks')

      await wrapper.get('[data-testid="confirm-modal-cancel"]').trigger('click')
      expect((modeSelect(wrapper).element as HTMLSelectElement).value).toBe('code')
      expect((wrapper.get('textarea').element as HTMLTextAreaElement).value).toBe('<p>Hello</p>')

      await modeSelect(wrapper).setValue('block')
      await wrapper.get('[data-testid="confirm-modal-confirm"]').trigger('click')
      api.updatePage.mockResolvedValue(page({ body: '[]' }))
      await saveButton(wrapper).trigger('click')
      await flushPromises()
      expect(api.updatePage).toHaveBeenCalledWith('contact', expect.objectContaining({ mode: 'block', body: [] }))
    } finally {
      wrapper.unmount()
    }
  })

  it('switches at once when the current mode is empty', async () => {
    const wrapper = await render(english(), page({ body: '[]' }))
    try {
      await modeSelect(wrapper).setValue('code')
      expect(dialog(wrapper).exists()).toBe(false)
      expect(wrapper.find('textarea').exists()).toBe(true)
    } finally {
      wrapper.unmount()
    }
  })
})

describe('block page editor leave guard', () => {
  const leave = async () => {
    const result = navigation.leave!()
    await flushPromises()
    return result
  }

  it('leaves without asking when nothing changed', async () => {
    const wrapper = await render()
    try {
      expect(await leave()).toBe(true)
      expect(await navigation.update!()).toBe(true)
      expect(wrapper.find('dialog').exists()).toBe(false)
      const event = new Event('beforeunload', { cancelable: true })
      window.dispatchEvent(event)
      expect(event.defaultPrevented).toBe(false)
    } finally {
      wrapper.unmount()
    }
  })

  it('asks before leaving with an unsaved edit, and Stay keeps the page', async () => {
    const wrapper = await render()
    try {
      await wrapper.get('input[placeholder="Heading (optional)"]').setValue('Changed')
      const result = leave()
      await flushPromises()
      const dialog = wrapper.get('dialog')
      expect(dialog.text()).toContain('Leave without saving?')
      expect(dialog.findAll('button').map(b => b.text()).filter(Boolean)).toEqual(['Stay', 'Discard', 'Publish'])

      await wrapper.get('[data-testid="leave-stay"]').trigger('click')
      expect(await result).toBe(false)
      expect(wrapper.find('dialog').exists()).toBe(false)
      expect(api.updatePage).not.toHaveBeenCalled()
    } finally {
      wrapper.unmount()
    }
  })

  it('leaves without saving on Discard', async () => {
    const wrapper = await render()
    try {
      await wrapper.get('input[placeholder="Heading (optional)"]').setValue('Changed')
      const result = leave()
      await flushPromises()
      await wrapper.get('[data-testid="leave-discard"]').trigger('click')
      expect(await result).toBe(true)
      expect(api.updatePage).not.toHaveBeenCalled()
    } finally {
      wrapper.unmount()
    }
  })

  it('saves and builds, then leaves, on Publish', async () => {
    const wrapper = await render()
    try {
      await wrapper.get('input[placeholder="Heading (optional)"]').setValue('Changed')
      const result = leave()
      await flushPromises()
      api.updatePage.mockResolvedValue(page())
      api.triggerBuild.mockResolvedValue(undefined)
      await wrapper.get('[data-testid="leave-save"]').trigger('click')
      expect(await result).toBe(true)
      expect(api.updatePage).toHaveBeenCalledWith('contact', expect.objectContaining({
        body: [{ ...blocks[0], heading: 'Changed' }, ...blocks.slice(1)],
      }))
      expect(api.triggerBuild).toHaveBeenCalled()
    } finally {
      wrapper.unmount()
    }
  })

  it('stays when Publish fails', async () => {
    const wrapper = await render()
    try {
      await wrapper.get('input[placeholder="Heading (optional)"]').setValue('Changed')
      const result = leave()
      await flushPromises()
      api.updatePage.mockRejectedValue(new Error('Disk full'))
      await wrapper.get('[data-testid="leave-save"]').trigger('click')
      expect(await result).toBe(false)
      expect(wrapper.text()).toContain('Disk full')
    } finally {
      wrapper.unmount()
    }
  })

  it('does not ask after the edit is saved', async () => {
    const wrapper = await render()
    try {
      await wrapper.get('input[placeholder="Heading (optional)"]').setValue('Changed')
      api.updatePage.mockResolvedValue(page())
      await wrapper.get('button.btn-primary').trigger('click')
      await flushPromises()
      expect(await leave()).toBe(true)
    } finally {
      wrapper.unmount()
    }
  })

  it('asks the browser before closing or reloading the tab with an unsaved edit', async () => {
    const wrapper = await render()
    try {
      await wrapper.get('input[placeholder="Heading (optional)"]').setValue('Changed')
      const event = new Event('beforeunload', { cancelable: true })
      window.dispatchEvent(event)
      expect(event.defaultPrevented).toBe(true)
    } finally {
      wrapper.unmount()
    }
  })
})

describe('block page editor publishing', () => {
  const status = (wrapper: Awaited<ReturnType<typeof render>>) => wrapper.get('[data-testid="publish-state"]').text()
  const publish = (wrapper: Awaited<ReturnType<typeof render>>) => wrapper.get('button.btn-primary')

  it('names the action Publish and has no Save & build', async () => {
    const wrapper = await render()
    try {
      expect(publish(wrapper).text()).toBe('Publish')
      expect(wrapper.text()).not.toContain('Save & build')
      expect(status(wrapper)).toBe('Published')
    } finally {
      wrapper.unmount()
    }
  })

  it('shows Unpublished changes after an edit and Published after Publish', async () => {
    const wrapper = await render()
    try {
      await wrapper.get('input[placeholder="Page title"]').setValue('Contact us')
      expect(status(wrapper)).toBe('Unpublished changes')
      api.updatePage.mockResolvedValue(page({ title: 'Contact us' }))
      api.triggerBuild.mockResolvedValue(undefined)
      await publish(wrapper).trigger('click')
      await flushPromises()
      expect(api.updatePage).toHaveBeenCalledTimes(1)
      expect(api.triggerBuild).toHaveBeenCalledTimes(1)
      expect(status(wrapper)).toBe('Published')
    } finally {
      wrapper.unmount()
    }
  })

  it('shows the publish failure when the build fails, and clears it on the next attempt', async () => {
    const wrapper = await render()
    try {
      await wrapper.get('input[placeholder="Page title"]').setValue('Contact us')
      api.updatePage.mockResolvedValue(page({ title: 'Contact us' }))
      api.triggerBuild.mockRejectedValueOnce(new Error('Build failed'))
      await publish(wrapper).trigger('click')
      await flushPromises()
      expect(status(wrapper)).toBe('Publish failed. The previous version is still live.')

      api.triggerBuild.mockResolvedValue(undefined)
      await publish(wrapper).trigger('click')
      await flushPromises()
      expect(status(wrapper)).toBe('Published')
    } finally {
      wrapper.unmount()
    }
  })

  const mountWith = (i18n = createI18n({ legacy: false, locale: 'en', messages: { en } })) => mount(LegacyPageEditor, {
    global: {
      plugins: [i18n],
      stubs: { RouterLink: { props: ['to'], template: '<a :href="String(to)"><slot /></a>' }, teleport: true },
    },
  })

  it('keeps Publish disabled and shows no status until the page has loaded', async () => {
    let load!: (p: PageFull) => void
    api.getPage.mockReturnValue(new Promise<PageFull>(resolve => { load = resolve }))
    const wrapper = mountWith()
    try {
      await flushPromises()
      expect(publish(wrapper).attributes('disabled')).toBeDefined()
      expect(wrapper.find('[data-testid="publish-state"]').exists()).toBe(false)
      load(page())
      await flushPromises()
      expect(publish(wrapper).attributes('disabled')).toBeUndefined()
      expect(status(wrapper)).toBe('Published')
    } finally {
      wrapper.unmount()
    }
  })

  it('keeps Publish off when the stored blocks cannot be parsed, so they are not overwritten', async () => {
    api.getPage.mockResolvedValue(page({ body: 'not json' }))
    const wrapper = mountWith()
    try {
      await flushPromises()
      expect(wrapper.find('[data-testid="publish-state"]').exists()).toBe(false)
      expect(publish(wrapper).attributes('disabled')).toBeDefined()
      expect(wrapper.text()).toContain('JSON')
      await publish(wrapper).trigger('click')
      await flushPromises()
      expect(api.updatePage).not.toHaveBeenCalled()
    } finally {
      wrapper.unmount()
    }
  })

  it('keeps Publish disabled and shows no status when the page failed to load', async () => {
    api.getPage.mockRejectedValue(new Error('Not found'))
    const wrapper = mountWith()
    try {
      await flushPromises()
      expect(publish(wrapper).attributes('disabled')).toBeDefined()
      expect(wrapper.text()).not.toContain('Published')
      expect(wrapper.find('[data-testid="publish-state"]').exists()).toBe(false)
    } finally {
      wrapper.unmount()
    }
  })
})

describe('image block alt text', () => {
  const altInput = (wrapper: Awaited<ReturnType<typeof render>>) => wrapper.get('input.image-alt')
  const decorative = (wrapper: Awaited<ReturnType<typeof render>>) => wrapper.findAll('label').find(label => label.text() === 'Decorative image')!.get('input[type="checkbox"]')

  it('shows the library alt text as the placeholder, and its own placeholder when the library has none', async () => {
    vi.mocked(getMediaMetadata).mockResolvedValueOnce({ alt_text: 'The office front door', can_edit: true })
    const wrapper = await render(undefined, page({ body: JSON.stringify([{ type: 'image', src: '/media/legacy/door.jpg', alt: '', caption: '', width: '' }, { type: 'image', src: 'legacy/none.jpg', alt: '', caption: '', width: '' }]) }))
    try {
      await flushPromises()
      expect(getMediaMetadata).toHaveBeenCalledWith('legacy/door.jpg')
      const fields = wrapper.findAll('input.image-alt')
      expect(fields.map(field => field.attributes('placeholder'))).toEqual(['The office front door', 'Alt text'])
    } finally {
      wrapper.unmount()
    }
  })

  it('clears and disables the alt text when the image is marked decorative, and saves the flag', async () => {
    vi.mocked(getMediaMetadata).mockResolvedValue({ can_edit: true })
    const wrapper = await render()
    try {
      await decorative(wrapper).setValue(true)
      expect((altInput(wrapper).element as HTMLInputElement).value).toBe('')
      expect(altInput(wrapper).attributes('disabled')).toBeDefined()
      api.updatePage.mockResolvedValue(page())
      api.triggerBuild.mockResolvedValue(undefined)
      await wrapper.get('button.btn-primary').trigger('click')
      await flushPromises()
      expect(api.updatePage).toHaveBeenCalledWith('contact', expect.objectContaining({
        body: [blocks[0], { ...blocks[1], alt: '', alt_decorative: true }, ...blocks.slice(2)],
      }))
      await decorative(wrapper).setValue(false)
      expect(altInput(wrapper).attributes('disabled')).toBeUndefined()
      await wrapper.get('button.btn-primary').trigger('click')
      await flushPromises()
      expect(api.updatePage).toHaveBeenLastCalledWith('contact', expect.objectContaining({
        body: [blocks[0], { ...blocks[1], alt: '' }, ...blocks.slice(2)],
      }))
    } finally {
      wrapper.unmount()
    }
  })
})
