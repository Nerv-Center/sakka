import { describe, it, expect, vi, beforeEach } from 'vitest'
import { mount, flushPromises, config } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'

config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]
import type { SpaceInfo, SpaceSectionTypeDef } from '@/api/types'

vi.mock('@/api/client', () => ({
  getSpace: vi.fn(),
  getSpaceSectionTypes: vi.fn(),
  listSpacePosts: vi.fn(),
  updateSpaceSettings: vi.fn(),
  getSettings: vi.fn(),
  getHeroStyles: vi.fn(),
}))

// Stub SectionsEditor so the shell tests don't depend on its internals.
// The shell under test is PortalSurface; SectionsEditor has its own test file.
vi.mock('./SectionsEditor.vue', () => ({
  default: {
    name: 'SectionsEditor',
    props: ['scope', 'modelValue', 'sectionTypes', 'posts', 'heroModes', 'theme', 'brand',
      'previewHeader', 'presets', 'expandPreset', 'readonly'],
    emits: ['update:modelValue'],
    template: '<div data-testid="sections-editor-stub" />',
  },
}))

import {
  getSpace, getSpaceSectionTypes, listSpacePosts, updateSpaceSettings, getSettings, getHeroStyles,
} from '@/api/client'
import PortalSurface from './PortalSurface.vue'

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

const CATALOG: SpaceSectionTypeDef[] = [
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

async function mountSurface(scope: SpaceInfo, fetched: SpaceInfo = scope, catalog: SpaceSectionTypeDef[] = CATALOG) {
  vi.mocked(getSpace).mockResolvedValue(fetched)
  vi.mocked(getSpaceSectionTypes).mockResolvedValue(catalog)
  vi.mocked(listSpacePosts).mockResolvedValue([])
  vi.mocked(getHeroStyles).mockResolvedValue([['focus', 'focus'], ['carousel', 'carousel']])
  vi.mocked(getSettings).mockResolvedValue(
    { config: { default_theme: 'vanilla-base' } } as never,
  )
  const wrapper = mount(PortalSurface, {
    props: { scope, canCustomize: true },
  })
  await flushPromises()
  return wrapper
}

beforeEach(() => {
  vi.clearAllMocks()
})

describe('PortalSurface — non-blog spaces', () => {
  it('shows the explanation instead of a dead editor (wiki landing = theme index)', async () => {
    const wrapper = await mountSurface(makeSpace({ space_type: 'wiki' }))
    expect(wrapper.find('[data-testid="portal-non-blog"]').exists()).toBe(true)
    expect(wrapper.find('[data-testid="portal-save"]').exists()).toBe(false)
    expect(vi.mocked(getSpace)).not.toHaveBeenCalled()
  })
})

describe('PortalSurface — shell structure', () => {
  it('renders the space-portal testid and the save button when loaded', async () => {
    const wrapper = await mountSurface(makeSpace(), makeSpace({ layout: 'magazine' }))
    expect(wrapper.find('[data-testid="space-portal"]').exists()).toBe(true)
    expect(wrapper.find('[data-testid="portal-save"]').exists()).toBe(true)
  })

  it('mounts SectionsEditor with the space scope', async () => {
    const scope = makeSpace()
    const wrapper = await mountSurface(scope)
    const editor = wrapper.findComponent({ name: 'SectionsEditor' })
    expect(editor.exists()).toBe(true)
    // Scope prop is the same SpaceInfo passed to PortalSurface.
    expect((editor.props('scope') as SpaceInfo).slug).toBe('example')
  })

  it('passes heroModes to SectionsEditor from getHeroStyles result', async () => {
    vi.mocked(getHeroStyles).mockResolvedValue([['carousel', 'carousel'], ['focus', 'focus']])
    const wrapper = await mountSurface(makeSpace())
    const editor = wrapper.findComponent({ name: 'SectionsEditor' })
    expect(editor.props('heroModes')).toEqual({ carousel: 'carousel', focus: 'focus' })
  })

  it('passes PresetDef[] with diagram components to SectionsEditor (not stripped {value,label}[])', async () => {
    const wrapper = await mountSurface(makeSpace())
    const editor = wrapper.findComponent({ name: 'SectionsEditor' })
    const presets = editor.props('presets') as Array<{ slug: string; name: string; diagram: unknown }>
    expect(presets).toBeTruthy()
    expect(presets.length).toBeGreaterThan(0)
    // Every preset must carry a diagram component (not undefined / null).
    for (const p of presets) {
      expect(p.diagram).toBeTruthy()
      expect(typeof p.diagram).toBe('object')
    }
    // Slugs must match the blogLayoutPresets (not 'value' keys).
    expect(presets.map(p => p.slug)).toContain('cards')
    expect(presets.map(p => p.slug)).toContain('magazine')
  })

  it('passes previewHeader containing the space name to SectionsEditor', async () => {
    const wrapper = await mountSurface(makeSpace({ name: 'My Blog' }))
    const editor = wrapper.findComponent({ name: 'SectionsEditor' })
    const header = editor.props('previewHeader') as string
    expect(header).toContain('site-header')
    expect(header).toContain('My Blog')
  })

  it('save button is disabled when sections are not dirty', async () => {
    const wrapper = await mountSurface(makeSpace(), makeSpace({ layout: 'magazine' }))
    expect(wrapper.find('[data-testid="portal-save"]').attributes('disabled')).toBeDefined()
  })

  it('save button is enabled when SectionsEditor emits a change', async () => {
    const wrapper = await mountSurface(makeSpace(), makeSpace({ layout: 'magazine' }))
    const editor = wrapper.findComponent({ name: 'SectionsEditor' })
    // Simulate SectionsEditor emitting an updated section list.
    await editor.vm.$emit('update:modelValue', [{ type: 'posts', section_style: 'grid' }, { type: 'masthead' }])
    await flushPromises()
    expect(wrapper.find('[data-testid="portal-save"]').attributes('disabled')).toBeUndefined()
  })
})

describe('PortalSurface — save', () => {
  it('writes explicit posts sections and clears the preset in one payload', async () => {
    const wrapper = await mountSurface(makeSpace(), makeSpace({ layout: 'magazine' }))
    // Simulate adding a section via SectionsEditor emit.
    const editor = wrapper.findComponent({ name: 'SectionsEditor' })
    await editor.vm.$emit('update:modelValue', [
      { type: 'posts', section_style: 'hero', limit: 4 },
      { type: 'posts', section_style: 'grid' },
      { type: 'posts', section_style: 'grid' },
    ])
    await flushPromises()

    vi.mocked(updateSpaceSettings).mockResolvedValue(
      makeSpace({ sections: [{ type: 'posts', section_style: 'hero', limit: 4 }] }),
    )

    const saveBtn = wrapper.find('[data-testid="portal-save"]')
    expect(saveBtn.attributes('disabled')).toBeUndefined()
    await saveBtn.trigger('click')
    await flushPromises()

    expect(vi.mocked(updateSpaceSettings)).toHaveBeenCalledWith('example', {
      sections: [
        { type: 'posts', section_style: 'hero', limit: 4 },
        { type: 'posts', section_style: 'grid' },
        { type: 'posts', section_style: 'grid' },
      ],
      layout: '',
    })
    // The save response re-snapshots state — no longer dirty.
    expect(wrapper.find('[data-testid="portal-save"]').attributes('disabled')).toBeDefined()
  })
})

describe('portal customization permission', () => {
  it('keeps the preview but disables edits and saves when customization is locked', async () => {
    const wrapper = await mountSurface(makeSpace())
    const editor = wrapper.getComponent({ name: 'SectionsEditor' })
    editor.vm.$emit('update:modelValue', [{ type: 'masthead' }])
    await wrapper.setProps({ canCustomize: false })
    expect(editor.props('readonly')).toBe(true)
    expect(wrapper.get('[data-testid="portal-save"]').attributes('disabled')).toBeDefined()
    expect(wrapper.text()).toContain('instance administrator')
    await wrapper.get('[data-testid="portal-save"]').trigger('click')
    await flushPromises()
    expect(updateSpaceSettings).not.toHaveBeenCalled()
  })
  it('requests permission refresh on a rejected save without discarding sections', async () => {
    const wrapper = await mountSurface(makeSpace())
    const editor = wrapper.getComponent({ name: 'SectionsEditor' })
    editor.vm.$emit('update:modelValue', [{ type: 'masthead' }])
    await flushPromises()
    vi.mocked(updateSpaceSettings).mockRejectedValueOnce(Object.assign(new Error('Restricted'), { status: 403 }))
    await wrapper.get('[data-testid="portal-save"]').trigger('click')
    await flushPromises()
    expect(wrapper.emitted('permission-denied')).toHaveLength(1)
    expect(editor.props('modelValue')).toEqual([{ type: 'masthead' }])
    expect(wrapper.text()).toContain('Restricted')
  })
})
