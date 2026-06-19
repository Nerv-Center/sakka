import { describe, it, expect, vi, beforeEach } from 'vitest'
import { mount, flushPromises, type VueWrapper } from '@vue/test-utils'
import type { SpaceInfo, SpaceSectionTypeDef } from '@/api/types'

vi.mock('@/api/client', () => ({
  getSpace: vi.fn(),
  getSpaceSectionTypes: vi.fn(),
  listSpacePosts: vi.fn(),
  updateSpaceSettings: vi.fn(),
  getSettings: vi.fn(),
  getSectionStyles: vi.fn(),
  getHeroStyles: vi.fn(),
  getHeroDecorators: vi.fn(),
}))

import {
  getSpace, getSpaceSectionTypes, listSpacePosts, updateSpaceSettings, getSettings, getSectionStyles,
  getHeroStyles, getHeroDecorators,
} from '@/api/client'
import PortalSurface from './PortalSurface.vue'

// Hero section catalog — mirrors the engine's SectionTypeDef for the `hero` type.
const HERO_CATALOG: SpaceSectionTypeDef[] = [
  {
    name: 'hero',
    label: 'Hero',
    fields: [
      { name: 'hero_style', label: 'Hero style', field_type: 'hero_style', default: 'focus' },
      { name: 'decorator', label: 'Decorator', field_type: 'hero_decorator', default: 'rune' },
      { name: 'mascot_size', label: 'Mascot size', field_type: 'select', default: 'lg', options: ['sm', 'md', 'lg', 'xl'] },
      { name: 'hero_image', label: 'Mascot image', field_type: 'image' },
      { name: 'top_bar', label: 'Top bar', field_type: 'boolean', default: false },
      { name: 'limit', label: 'Item count', field_type: 'number', default: 5 },
    ],
  },
  { name: 'masthead', label: 'Masthead', fields: [] },
]

// The collapsed vocabulary: one `posts` type whose arrangement is a
// `section_style` prop, plus the bespoke `masthead`. Mirrors section_types().
const CATALOG = [
  {
    name: 'posts',
    label: 'Posts',
    fields: [
      { name: 'section_style', label: 'Style', field_type: 'section_style', default: 'grid' },
      { name: 'limit', label: 'Posts to show', field_type: 'number' },
    ],
  },
  { name: 'masthead', label: 'Masthead', fields: [] },
]

const STYLES = ['columns', 'editorial', 'grid', 'hero', 'lead', 'list', 'masonry']

function makeSpace(over: Record<string, unknown> = {}): SpaceInfo {
  return {
    slug: 'example',
    name: 'Example',
    description: 'A space',
    space_type: 'blog',
    visibility: 'public',
    layout: null,
    sections: null,
    theme: null,
    ...over,
  } as SpaceInfo
}

const PresetPickerStub = {
  name: 'PresetPicker',
  props: ['modelValue', 'presets'],
  emits: ['update:modelValue'],
  template: '<div />',
}

async function mountSurface(scope: SpaceInfo, fetched: SpaceInfo = scope, catalog: SpaceSectionTypeDef[] = CATALOG) {
  vi.mocked(getSpace).mockResolvedValue(fetched)
  vi.mocked(getSpaceSectionTypes).mockResolvedValue(catalog)
  vi.mocked(listSpacePosts).mockResolvedValue([])
  vi.mocked(getSectionStyles).mockResolvedValue(STYLES)
  vi.mocked(getHeroStyles).mockResolvedValue([['focus', 'focus'], ['carousel', 'carousel']])
  vi.mocked(getHeroDecorators).mockResolvedValue([['rune', true], ['plain', false]])
  vi.mocked(getSettings).mockResolvedValue(
    { config: { default_theme: 'vanilla-base' } } as never,
  )
  const wrapper = mount(PortalSurface, {
    props: { scope },
    global: { stubs: { PresetPicker: PresetPickerStub } },
  })
  await flushPromises() // usePageLoad: sections + theme resolve
  await flushPromises() // child SectionStyleGallery: getSectionStyles resolves
  return wrapper
}

/** The arrangement each section row shows as selected in its style gallery. */
function rowStyles(wrapper: VueWrapper): (string | undefined)[] {
  return wrapper.findAll('[data-testid="portal-section-row"]').map((row) => {
    const sel = row.find('.ssg-tile.is-selected')
    return sel.exists() ? sel.attributes('data-style') : undefined
  })
}

function rowLabels(wrapper: VueWrapper): string[] {
  return wrapper.findAll('[data-testid="portal-section-row"] .row-label').map((r) => r.text())
}

beforeEach(() => {
  vi.clearAllMocks()
  // renderPreview posts the built document to the preview-token endpoint.
  vi.stubGlobal('fetch', vi.fn().mockResolvedValue({
    ok: true,
    json: async () => ({ token: 'tok' }),
  }))
})

describe('PortalSurface — effective sections', () => {
  it('expands a layout preset into styled posts sections', async () => {
    const wrapper = await mountSurface(makeSpace(), makeSpace({ layout: 'magazine' }))
    // magazine = a hero feature + a grid of the rest; both are `posts` now.
    expect(rowLabels(wrapper)).toEqual(['Posts', 'Posts'])
    expect(rowStyles(wrapper)).toEqual(['hero', 'grid'])
  })

  it('shows an explicit posts section with its style and limit', async () => {
    const wrapper = await mountSurface(
      makeSpace(),
      makeSpace({ sections: [{ type: 'posts', section_style: 'list', limit: 5 }] }),
    )
    expect(rowLabels(wrapper)).toEqual(['Posts'])
    expect(rowStyles(wrapper)).toEqual(['list'])
    expect((wrapper.find('.field-input').element as HTMLInputElement).value).toBe('5')
  })
})

describe('PortalSurface — editing', () => {
  it('adds, moves, and removes sections', async () => {
    const wrapper = await mountSurface(makeSpace(), makeSpace({ layout: 'cards' }))
    expect(wrapper.findAll('[data-testid="portal-section-row"]')).toHaveLength(1)

    await wrapper.find('[data-testid="portal-add-masthead"]').trigger('click')
    expect(rowLabels(wrapper)).toEqual(['Posts', 'Masthead'])

    // Move the masthead up, then remove the posts section.
    await wrapper.findAll('[title="Move up"]')[1]!.trigger('click')
    expect(rowLabels(wrapper)).toEqual(['Masthead', 'Posts'])

    await wrapper.findAll('[title="Remove"]')[1]!.trigger('click')
    expect(rowLabels(wrapper)).toEqual(['Masthead'])
  })

  it('prefills the list from a preset quick-start', async () => {
    const wrapper = await mountSurface(makeSpace(), makeSpace({ layout: 'cards' }))
    wrapper.findComponent({ name: 'PresetPicker' }).vm.$emit('update:modelValue', 'broadsheet')
    await flushPromises()
    // broadsheet = masthead + a lead story + columns of the rest.
    expect(rowLabels(wrapper)).toEqual(['Masthead', 'Posts', 'Posts'])
    expect(rowStyles(wrapper)).toEqual([undefined, 'lead', 'columns'])
  })
})

describe('PortalSurface — save', () => {
  it('writes explicit posts sections and clears the preset in one payload', async () => {
    const wrapper = await mountSurface(makeSpace(), makeSpace({ layout: 'magazine' }))
    vi.mocked(updateSpaceSettings).mockResolvedValue(
      makeSpace({ sections: [{ type: 'posts', section_style: 'hero', limit: 4 }] }),
    )

    await wrapper.find('[data-testid="portal-add-posts"]').trigger('click')
    const saveBtn = wrapper.find('[data-testid="portal-save"]')
    expect(saveBtn.attributes('disabled')).toBeUndefined()
    await saveBtn.trigger('click')
    await flushPromises()

    expect(vi.mocked(updateSpaceSettings)).toHaveBeenCalledWith('example', {
      sections: [
        { type: 'posts', section_style: 'hero', limit: 4 },
        { type: 'posts', section_style: 'grid' },
        { type: 'posts', section_style: 'grid' }, // the freshly added section, default style
      ],
      layout: '',
    })
    // The save response re-snapshots state — no longer dirty.
    expect(wrapper.find('[data-testid="portal-save"]').attributes('disabled')).toBeDefined()
  })
})

describe('PortalSurface — preview', () => {
  it('cache-busts the preview theme assets so a fresh session is not served stale CSS', async () => {
    const fetchMock = vi.fn().mockResolvedValue({ ok: true, json: async () => ({ token: 'tok' }) })
    vi.stubGlobal('fetch', fetchMock)
    await mountSurface(makeSpace(), makeSpace({ layout: 'cards' }))
    // renderPreview is debounced ~200ms after the sections watch fires.
    await new Promise((r) => setTimeout(r, 260))
    await flushPromises()

    const call = fetchMock.mock.calls.find((c) => String(c[0]).includes('/api/preview/html'))
    expect(call, 'preview render should POST the built document').toBeTruthy()
    const html = JSON.parse((call![1] as RequestInit).body as string).html as string
    expect(html).toMatch(/\/static\/themes\/vanilla-base\/style\.css\?v=\d+/)
    expect(html).toMatch(/\/static\/themes\/vanilla-base\/theme\.js\?v=\d+/)
  })
})

describe('PortalSurface — non-blog spaces', () => {
  it('shows the explanation instead of a dead editor (wiki landing = theme index)', async () => {
    const wrapper = await mountSurface(makeSpace({ space_type: 'wiki' }))
    expect(wrapper.find('[data-testid="portal-non-blog"]').exists()).toBe(true)
    expect(wrapper.find('[data-testid="portal-save"]').exists()).toBe(false)
    expect(vi.mocked(getSpace)).not.toHaveBeenCalled()
  })
})

describe('PortalSurface — hero section fields', () => {
  it('renders hero-style-gallery and a select for mascot_size when a hero section is added', async () => {
    // Start with an explicit hero section so no preset expansion fires.
    const wrapper = await mountSurface(
      makeSpace(),
      makeSpace({ sections: [{ type: 'hero' }] }),
      HERO_CATALOG,
    )
    await flushPromises()

    const rows = wrapper.findAll('[data-testid="portal-section-row"]')
    expect(rows).toHaveLength(1)
    expect(rows[0]!.find('.row-label').text()).toBe('Hero')

    // The hero_style field arm must render the HeroStyleGallery.
    expect(rows[0]!.find('[data-testid="hero-style-gallery"]').exists()).toBe(true)

    // The mascot_size field is a `select` type — must render a <select> element.
    expect(rows[0]!.find('select').exists()).toBe(true)
  })

  it('renders hero-decorator-gallery for the decorator field', async () => {
    const wrapper = await mountSurface(
      makeSpace(),
      makeSpace({ sections: [{ type: 'hero' }] }),
      HERO_CATALOG,
    )
    await flushPromises()

    const row = wrapper.find('[data-testid="portal-section-row"]')
    expect(row.find('[data-testid="hero-decorator-gallery"]').exists()).toBe(true)
  })

  it('renders an input for the image field and a checkbox for the boolean field', async () => {
    const wrapper = await mountSurface(
      makeSpace(),
      makeSpace({ sections: [{ type: 'hero' }] }),
      HERO_CATALOG,
    )
    await flushPromises()

    const row = wrapper.find('[data-testid="portal-section-row"]')
    // hero_image is type 'image' — a text input with placeholder 'media/…'
    const textInputs = row.findAll('input[type="text"]')
    expect(textInputs.length).toBeGreaterThan(0)
    // top_bar is type 'boolean' — a checkbox
    const checkbox = row.find('input[type="checkbox"]')
    expect(checkbox.exists()).toBe(true)
  })

  it('preserves the numeric limit fallback for posts sections', async () => {
    const wrapper = await mountSurface(makeSpace(), makeSpace({ sections: [{ type: 'posts', section_style: 'grid', limit: 3 }] }))
    await flushPromises()

    const row = wrapper.find('[data-testid="portal-section-row"]')
    // Must still have the number input for posts limit.
    const numInput = row.find('input[type="number"]')
    expect(numInput.exists()).toBe(true)
    expect((numInput.element as HTMLInputElement).value).toBe('3')
  })

  it('renders friendly labels for hero source select options', async () => {
    const heroWithSource: SpaceSectionTypeDef[] = [
      {
        name: 'hero',
        label: 'Hero',
        fields: [
          { name: 'source', label: 'Post source', field_type: 'select', default: 'recent', options: ['recent', 'picked', 'spaces'] },
        ],
      },
    ]
    const wrapper = await mountSurface(
      makeSpace(),
      makeSpace({ sections: [{ type: 'hero' }] }),
      heroWithSource,
    )
    await flushPromises()

    const html = wrapper.html()
    expect(html).toContain('Feature blogs')
    expect(html).toContain('Recent posts')
  })
})
