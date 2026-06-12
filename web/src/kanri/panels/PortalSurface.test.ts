import { describe, it, expect, vi, beforeEach } from 'vitest'
import { mount, flushPromises } from '@vue/test-utils'
import type { SpaceInfo } from '@/api/types'

vi.mock('@/api/client', () => ({
  getSpace: vi.fn(),
  getSpaceSectionTypes: vi.fn(),
  listSpacePosts: vi.fn(),
  updateSpaceSettings: vi.fn(),
  getSettings: vi.fn(),
}))

import {
  getSpace, getSpaceSectionTypes, listSpacePosts, updateSpaceSettings, getSettings,
} from '@/api/client'
import PortalSurface from './PortalSurface.vue'

const CATALOG = [
  { name: 'masthead', label: 'Masthead', fields: [] },
  { name: 'post_hero', label: 'Hero Feature', fields: [{ name: 'sidebar_count', label: 'Sidebar posts', field_type: 'number', default: 3 }] },
  { name: 'post_lead', label: 'Lead Story', fields: [{ name: 'sidebar_count', label: 'Sidebar posts', field_type: 'number', default: 4 }] },
  { name: 'post_grid', label: 'Card Grid', fields: [{ name: 'limit', label: 'Max posts', field_type: 'number' }] },
  { name: 'post_masonry', label: 'Masonry Gallery', fields: [{ name: 'limit', label: 'Max posts', field_type: 'number' }] },
  { name: 'post_list', label: 'Dense List', fields: [{ name: 'limit', label: 'Max posts', field_type: 'number' }] },
  { name: 'post_columns', label: 'Story Columns', fields: [{ name: 'limit', label: 'Max posts', field_type: 'number' }] },
]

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

async function mountSurface(scope: SpaceInfo, fetched: SpaceInfo = scope) {
  vi.mocked(getSpace).mockResolvedValue(fetched)
  vi.mocked(getSpaceSectionTypes).mockResolvedValue(CATALOG)
  vi.mocked(listSpacePosts).mockResolvedValue([])
  vi.mocked(getSettings).mockResolvedValue(
    { config: { default_theme: 'vanilla-base' } } as never,
  )
  const wrapper = mount(PortalSurface, {
    props: { scope },
    global: { stubs: { PresetPicker: PresetPickerStub } },
  })
  await flushPromises()
  return wrapper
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
  it('expands the layout preset when no explicit sections exist', async () => {
    const wrapper = await mountSurface(makeSpace(), makeSpace({ layout: 'magazine' }))
    const labels = wrapper.findAll('[data-testid="portal-section-row"] .row-label').map(r => r.text())
    expect(labels).toEqual(['Hero Feature', 'Card Grid'])
  })

  it('shows explicit sections verbatim when set', async () => {
    const wrapper = await mountSurface(
      makeSpace(),
      makeSpace({ sections: [{ type: 'post_list', limit: 5 }] }),
    )
    const labels = wrapper.findAll('[data-testid="portal-section-row"] .row-label').map(r => r.text())
    expect(labels).toEqual(['Dense List'])
    expect((wrapper.find('.field-input').element as HTMLInputElement).value).toBe('5')
  })
})

describe('PortalSurface — editing', () => {
  it('adds, moves, and removes sections', async () => {
    const wrapper = await mountSurface(makeSpace(), makeSpace({ layout: 'cards' }))
    expect(wrapper.findAll('[data-testid="portal-section-row"]')).toHaveLength(1)

    await wrapper.find('[data-testid="portal-add-masthead"]').trigger('click')
    let labels = wrapper.findAll('.row-label').map(r => r.text())
    expect(labels).toEqual(['Card Grid', 'Masthead'])

    // Move the masthead up, then remove the grid.
    await wrapper.findAll('[title="Move up"]')[1]!.trigger('click')
    labels = wrapper.findAll('.row-label').map(r => r.text())
    expect(labels).toEqual(['Masthead', 'Card Grid'])

    await wrapper.findAll('[title="Remove"]')[1]!.trigger('click')
    labels = wrapper.findAll('.row-label').map(r => r.text())
    expect(labels).toEqual(['Masthead'])
  })

  it('prefills the list from a preset quick-start', async () => {
    const wrapper = await mountSurface(makeSpace(), makeSpace({ layout: 'cards' }))
    wrapper.findComponent({ name: 'PresetPicker' }).vm.$emit('update:modelValue', 'broadsheet')
    await flushPromises()
    const labels = wrapper.findAll('.row-label').map(r => r.text())
    expect(labels).toEqual(['Masthead', 'Lead Story', 'Story Columns'])
  })
})

describe('PortalSurface — save', () => {
  it('writes explicit sections and clears the preset in one payload', async () => {
    const wrapper = await mountSurface(makeSpace(), makeSpace({ layout: 'magazine' }))
    vi.mocked(updateSpaceSettings).mockResolvedValue(
      makeSpace({ sections: [{ type: 'post_hero', sidebar_count: 3 }, { type: 'post_grid' }, { type: 'post_list' }] }),
    )

    await wrapper.find('[data-testid="portal-add-post_list"]').trigger('click')
    const saveBtn = wrapper.find('[data-testid="portal-save"]')
    expect(saveBtn.attributes('disabled')).toBeUndefined()
    await saveBtn.trigger('click')
    await flushPromises()

    expect(vi.mocked(updateSpaceSettings)).toHaveBeenCalledWith('example', {
      sections: [
        { type: 'post_hero', sidebar_count: 3 },
        { type: 'post_grid' },
        { type: 'post_list' },
      ],
      layout: '',
    })
    // The save response re-snapshots state — no longer dirty.
    expect(wrapper.find('[data-testid="portal-save"]').attributes('disabled')).toBeDefined()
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
