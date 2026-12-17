import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { enableAutoUnmount, flushPromises, mount, type VueWrapper } from '@vue/test-utils'
import type { Plugin } from 'vue'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import type { Remix } from '@/api/types'
import RemixEditorPage from './RemixEditorPage.vue'

const api = vi.hoisted(() => ({
  listRemixesForFile: vi.fn(), createRemix: vi.fn(), updateRemix: vi.fn(), deleteRemix: vi.fn(), getRemixUsage: vi.fn(),
}))
vi.mock('@/api/client', () => api)
vi.mock('vue-router', () => ({ useRoute: () => ({ params: { filename: 'photo.jpg' } }) }))

enableAutoUnmount(afterEach)

function remix(id: number, label: string): Remix {
  return { id, filename: 'photo.jpg', label, transforms: '{"focal":"30% 40%"}', created_at: 0, updated_at: 0 }
}

beforeEach(() => {
  vi.clearAllMocks()
  api.listRemixesForFile.mockResolvedValue([remix(1, 'Face crop'), remix(2, 'Banner')])
  api.getRemixUsage.mockImplementation(async (id: number) => ({ spaces: id === 1 ? ['example'] : [] }))
})

async function render(i18n: Plugin = createI18n({ legacy: false, locale: 'en', messages: { en } }), stubs: Record<string, unknown> = {}) {
  const wrapper = mount(RemixEditorPage, { global: {
    plugins: [i18n],
    stubs: { RouterLink: { props: ['to'], template: '<a :href="String(to)"><slot /></a>' }, ...stubs },
  } })
  await flushPromises()
  return wrapper
}

// A fixed white or black colour utility (`text-white/40`, `border-white/10`,
// `hover:bg-white/5`, ...) ignores the admin colour scheme: on the light admin
// surface it draws white on near-white.
const FIXED_COLOUR = /(^|:)(text|bg|border|ring|divide)-(white|black)(\/\d+)?$/

// The focal-point circle and guide lines are drawn over the photo, so they
// stay white. Everything else sits on an admin surface.
function chromeOf(wrapper: VueWrapper) {
  const overlay = wrapper.find('img').exists() ? wrapper.get('img').element.parentElement! : null
  return wrapper.findAll('*').filter(el => !overlay?.contains(el.element))
}

function fixedColours(elements: ReturnType<typeof chromeOf>) {
  return elements.flatMap(el =>
    el.classes().filter(c => FIXED_COLOUR.test(c)).map(c => `<${el.element.tagName.toLowerCase()}> ${c}`))
}

describe('image remix editor colours', () => {
  it('colours its chrome with admin tokens so both colour schemes are readable', async () => {
    const wrapper = await render()
    // Sanity: the page loaded with the first remix selected and its usage listed.
    expect(wrapper.text()).toContain('Remix: photo.jpg')
    expect(wrapper.text()).toContain('Face crop')
    expect(wrapper.text()).toContain('Used by')
    expect(wrapper.text()).toContain('30%, 40%')

    expect(fixedColours(chromeOf(wrapper))).toEqual([])
  })

  it('reads the selected remix against its tint and keeps the rest muted', async () => {
    const wrapper = await render()
    const row = (label: string) => wrapper.findAll('span.truncate').find(s => s.text() === label)!.element.closest('.remix-row')!
    expect(Array.from(row('Face crop').classList)).toEqual(expect.arrayContaining(['bg-admin-rail-accent-soft', 'text-admin-fg']))
    expect(Array.from(row('Banner').classList)).toContain('text-admin-muted')
    expect(Array.from(row('Banner').classList)).toContain('hover:text-admin-fg')
  })

  it('draws the delete button on the danger tint on hover, not in a fixed red', async () => {
    const wrapper = await render()
    for (const button of wrapper.findAll('.remix-delete')) {
      expect(button.classes()).toEqual(expect.arrayContaining(['hover:bg-admin-danger-soft', 'hover:text-admin-danger-text']))
      expect(button.classes().filter(c => /red/.test(c))).toEqual([])
    }
  })

  it('keeps the focal point ring white so it shows over the photo', async () => {
    const wrapper = await render()
    const overlay = wrapper.get('img').element.parentElement!
    const ring = overlay.querySelector('[data-testid="focal-picker-point"]')!
    expect(Array.from(ring.classList)).toContain('border-white')
  })

  it('colours the empty state with admin tokens', async () => {
    api.listRemixesForFile.mockResolvedValue([])
    const wrapper = await render()
    expect(wrapper.text()).toContain('No remixes yet.')
    expect(wrapper.find('img').exists()).toBe(false)
    expect(fixedColours(chromeOf(wrapper))).toEqual([])
  })
})

/** A test locale, `xx`, that replaces some of the editor's English strings. */
function testLocale(strings: Record<string, string>) {
  const xx = { ...en, pages: { ...en.pages, remixEditorPage: { ...en.pages.remixEditorPage, ...strings } } }
  return createI18n({ legacy: false, locale: 'xx', messages: { en, xx } })
}

/** Renders in the `xx` test locale. The focal point picker's strings sit in its own scope, which has
 *  English only, so under `xx` they fall back with a warning; the picker is stubbed. */
function renderInLocale(strings: Record<string, string>) {
  return render(testLocale(strings), { FocalPointPicker: true })
}

describe('image remix editor labels', () => {
  it('names the icon-only back link in the active locale', async () => {
    const wrapper = await renderInLocale({ backToMedia: 'xx Back to media' })
    expect(wrapper.get('a[href="/media"]').attributes('aria-label')).toBe('xx Back to media')
  })

  it('names each icon-only delete button in the active locale', async () => {
    const wrapper = await renderInLocale({ deleteRemix: 'xx Delete remix' })
    const rows = wrapper.findAll('span.truncate').map(label => label.element.closest('.remix-row')!)
    expect(rows.map(row => row.querySelector('.remix-delete')?.getAttribute('aria-label'))).toEqual(['xx Delete remix', 'xx Delete remix'])
  })

  it('titles its cards in the active locale', async () => {
    const wrapper = await renderInLocale({ remixesTitle: 'xx Remixes', settingsTitle: 'xx Settings', usedByTitle: 'xx Used by' })
    expect(wrapper.findAll('h2').map(title => title.text())).toEqual(['xx Remixes', 'xx Settings', 'xx Used by'])
  })
})

describe('image remix editor messages', () => {
  // An error without a message, so the editor falls back to its own text.
  const failure = new Error()
  const button = (wrapper: VueWrapper, text: string) => wrapper.findAll('button').find(b => b.text() === text)!

  it('reports a failed load in the active locale', async () => {
    api.listRemixesForFile.mockRejectedValue(failure)
    const wrapper = await renderInLocale({ loadFailed: 'xx Failed to load remixes' })
    expect(wrapper.text()).toContain('xx Failed to load remixes')
  })

  it('reports a failed save in the active locale', async () => {
    api.updateRemix.mockRejectedValue(failure)
    const wrapper = await renderInLocale({ saveFailed: 'xx Failed to save' })
    await button(wrapper, 'Save').trigger('click')
    await flushPromises()
    expect(wrapper.text()).toContain('xx Failed to save')
  })

  it('reports a failed create in the active locale', async () => {
    api.createRemix.mockRejectedValue(failure)
    const wrapper = await renderInLocale({ createFailed: 'xx Failed to create' })
    await button(wrapper, 'New remix').trigger('click')
    await flushPromises()
    expect(wrapper.text()).toContain('xx Failed to create')
  })

  it('names a new remix in the active locale', async () => {
    api.createRemix.mockResolvedValue(remix(3, 'xx New remix'))
    const wrapper = await renderInLocale({ defaultLabel: 'xx New remix' })
    await button(wrapper, 'New remix').trigger('click')
    await flushPromises()
    expect(api.createRemix).toHaveBeenCalledWith({ filename: 'photo.jpg', label: 'xx New remix', transforms: {} })
  })
})

describe('image remix list', () => {
  it('lists each remix as a button that selects it', async () => {
    api.listRemixesForFile.mockResolvedValue([remix(1, 'Face crop'), { ...remix(2, 'Banner'), transforms: '{"focal":"70% 20%"}' }])
    const wrapper = await render()
    const buttons = wrapper.findAll('button').filter(button => ['Face crop', 'Banner'].includes(button.text()))
    expect(buttons.map(button => button.text())).toEqual(['Face crop', 'Banner'])
    // Screen readers hear which remix is selected, as the tint shows it on screen.
    expect(buttons.map(button => button.attributes('aria-current'))).toEqual(['true', undefined])

    await buttons[1]!.trigger('click')
    expect(wrapper.text()).toContain('70%, 20%')
    expect(buttons.map(button => button.attributes('aria-current'))).toEqual([undefined, 'true'])
  })
})

describe('image remix editor without remixes', () => {
  it('leaves out the side panels until the first remix exists', async () => {
    api.listRemixesForFile.mockResolvedValue([])
    api.createRemix.mockResolvedValue(remix(3, 'New remix'))
    const wrapper = await render()
    expect(wrapper.text()).toContain('No remixes yet.')
    expect(wrapper.findAll('h2').map(title => title.text())).toEqual([])

    await wrapper.findAll('button').find(button => button.text() === 'Create first remix')!.trigger('click')
    await flushPromises()
    expect(wrapper.findAll('h2').map(title => title.text())).toEqual(['Remixes', 'Settings', 'Used by'])
  })
})

describe('image remix usage list', () => {
  it('links each space to its home page, /s/<slug>', async () => {
    const wrapper = await render()
    const links = wrapper.findAll('a').filter(a => a.text() === 'example')
    expect(links.map(a => a.attributes('href'))).toEqual(['/s/example'])
  })
})

describe('image remix focal point', () => {
  const button = (wrapper: VueWrapper, text: string) => wrapper.findAll('button').find(b => b.text() === text)!

  /** Gives the photo a 400x200 layout at the top left of the page, as jsdom lays nothing out. */
  function stubPhoto(wrapper: VueWrapper) {
    const box = wrapper.get('[data-testid="focal-picker-image"]')
    box.element.getBoundingClientRect = () => ({
      left: 0, top: 0, right: 400, bottom: 200, width: 400, height: 200, x: 0, y: 0, toJSON: () => ({}),
    })
    return box
  }

  it('saves a picked point as whole percentages', async () => {
    api.updateRemix.mockImplementation(async (id: number, data: { label: string; transforms: Record<string, unknown> }) =>
      ({ ...remix(id, data.label), transforms: JSON.stringify(data.transforms) }))
    const wrapper = await render()
    await button(wrapper, 'Change').trigger('click')
    await stubPhoto(wrapper).trigger('click', { clientX: 101, clientY: 149 })
    await button(wrapper, 'Done').trigger('click')
    expect(wrapper.text()).toContain('25%, 75%')

    await button(wrapper, 'Save').trigger('click')
    await flushPromises()
    expect(api.updateRemix).toHaveBeenCalledWith(1, { label: 'Face crop', transforms: { focal: '25% 75%' } })
  })

  it('saves a cleared point as a remix without its own focal point', async () => {
    api.updateRemix.mockImplementation(async (id: number) => ({ ...remix(id, 'Face crop'), transforms: '{}' }))
    const wrapper = await render()
    await button(wrapper, 'Change').trigger('click')
    await button(wrapper, 'Clear').trigger('click')
    expect(wrapper.text()).toContain('Not set')

    await button(wrapper, 'Save').trigger('click')
    await flushPromises()
    expect(api.updateRemix).toHaveBeenCalledWith(1, { label: 'Face crop', transforms: {} })
  })

  it('shows a remix without a focal point as not set', async () => {
    api.listRemixesForFile.mockResolvedValue([{ ...remix(1, 'Face crop'), transforms: '{}' }])
    const wrapper = await render()
    expect(wrapper.text()).toContain('Not set')
    expect(button(wrapper, 'Set')).toBeDefined()
  })

  // A focal point of its own would override the image's for every new remix.
  it('creates a remix without a focal point of its own', async () => {
    api.createRemix.mockImplementation(async (data: { label: string; transforms: Record<string, unknown> }) =>
      ({ ...remix(3, data.label), transforms: JSON.stringify(data.transforms) }))
    const wrapper = await render()
    await button(wrapper, 'New remix').trigger('click')
    await flushPromises()
    expect(api.createRemix).toHaveBeenCalledWith({ filename: 'photo.jpg', label: 'New remix', transforms: {} })
    expect(wrapper.text()).toContain('Not set')
  })
})
