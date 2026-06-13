import { describe, it, expect, vi, beforeEach } from 'vitest'
import { mount, flushPromises } from '@vue/test-utils'
import type { SpaceInfo } from '@/api/types'

vi.mock('@/api/client', () => ({
  updateSpaceSettings: vi.fn().mockResolvedValue({}),
  listRemixesForFile: vi.fn().mockResolvedValue([]),
  getSettings: vi.fn().mockResolvedValue({ config: { default_theme: 'vanilla-base' } }),
  getComponentConfig: vi.fn().mockResolvedValue({ values: { image_style: 'dominant' } }),
}))

import { updateSpaceSettings } from '@/api/client'
import PresentationSection from './PresentationSection.vue'

// router-link appears in the remix section (only shown when cover is set);
// stub it globally so mount doesn't need a real router.
const routerLinkStub = { template: '<a><slot /></a>' }

function makeSpace(over: Record<string, unknown> = {}): SpaceInfo {
  return {
    slug: 'docs',
    name: 'Docs',
    space_type: 'blog',
    visibility: 'public',
    ...over,
  } as SpaceInfo
}

beforeEach(() => vi.clearAllMocks())

describe('PresentationSection — Chapter preset', () => {
  it('reveals kicker + accent when Chapter is picked, and saves them', async () => {
    const wrapper = mount(PresentationSection, {
      props: { space: makeSpace() },
      global: {
        stubs: {
          MediaPickerModal: true,
          RouterLink: routerLinkStub,
          ColorSeedInput: {
            props: ['modelValue'],
            emits: ['update:modelValue'],
            template:
              '<input class="accent-stub" :value="modelValue" @input="$emit(\'update:modelValue\', $event.target.value)">',
          },
        },
      },
    })
    await flushPromises()

    // The space defaults to no special display mode, so the kicker is hidden —
    // assert that BEFORE picking chapter, so the "reveal" is genuinely tested
    // (otherwise a regression leaking the field to all modes would pass).
    expect(wrapper.find('[data-testid="presentation-card-label"]').exists()).toBe(false)

    // Pick "chapter" in the Card Display select.
    await wrapper.find('[data-testid="presentation-card-display"]').setValue('chapter')
    await flushPromises()

    // Kicker label input and accent color input must now be visible.
    const label = wrapper.find('[data-testid="presentation-card-label"]')
    expect(label.exists()).toBe(true)

    await label.setValue('Chapter 1')
    await wrapper.find('.accent-stub').setValue('#21bc6b')

    await wrapper.find('[data-testid="presentation-save"]').trigger('click')
    await flushPromises()

    expect(vi.mocked(updateSpaceSettings)).toHaveBeenCalledOnce()
    expect(vi.mocked(updateSpaceSettings)).toHaveBeenCalledWith(
      'docs',
      expect.objectContaining({
        cover_display: 'chapter',
        card_label: 'Chapter 1',
        accent_color: '#21bc6b',
      }),
    )
  })

  it('does not send card_label/accent for a plain display mode', async () => {
    const wrapper = mount(PresentationSection, {
      props: { space: makeSpace({ cover_display: 'dominant' }) },
      global: {
        stubs: {
          MediaPickerModal: true,
          RouterLink: routerLinkStub,
          ColorSeedInput: true,
        },
      },
    })
    await flushPromises()

    await wrapper.find('[data-testid="presentation-save"]').trigger('click')
    await flushPromises()

    expect(vi.mocked(updateSpaceSettings)).toHaveBeenCalledOnce()
    const [, payload] = vi.mocked(updateSpaceSettings).mock.calls[0]!
    // For a non-chapter/custom mode, save() sends empty strings for both fields.
    expect(payload.card_label).toBe('')
    expect(payload.accent_color).toBe('')
  })

  it('persists the feature card display mode', async () => {
    const wrapper = mount(PresentationSection, {
      props: { space: makeSpace() },
      global: { stubs: { MediaPickerModal: true, RouterLink: routerLinkStub, ColorSeedInput: true } },
    })
    await flushPromises()
    await wrapper.find('[data-testid="presentation-card-display"]').setValue('feature')
    await wrapper.find('[data-testid="presentation-save"]').trigger('click')
    await flushPromises()
    expect(vi.mocked(updateSpaceSettings)).toHaveBeenCalledOnce()
    const [, payload] = vi.mocked(updateSpaceSettings).mock.calls[0]!
    expect(payload.cover_display).toBe('feature')
  })

  it('persists the card source for the feature card', async () => {
    const wrapper = mount(PresentationSection, {
      props: { space: makeSpace({ cover_display: 'feature' }) },
      global: { stubs: { MediaPickerModal: true, RouterLink: routerLinkStub, ColorSeedInput: true } },
    })
    await flushPromises()
    await wrapper.find('[data-testid="presentation-card-source"]').setValue('og')
    await wrapper.find('[data-testid="presentation-save"]').trigger('click')
    await flushPromises()
    const [, payload] = vi.mocked(updateSpaceSettings).mock.calls[0]!
    expect(payload.card_source).toBe('og')
  })

  it('persists the chosen card animation', async () => {
    const wrapper = mount(PresentationSection, {
      props: { space: makeSpace({ cover_display: 'feature' }) },
      global: { stubs: { MediaPickerModal: true, RouterLink: routerLinkStub, ColorSeedInput: true } },
    })
    await flushPromises()
    await wrapper.find('[data-testid="presentation-card-source"]').setValue('animation')
    await flushPromises()
    await wrapper.find('.fx-tile.fx-aurora').trigger('click')
    await wrapper.find('[data-testid="presentation-save"]').trigger('click')
    await flushPromises()
    const [, payload] = vi.mocked(updateSpaceSettings).mock.calls[0]!
    expect(payload.card_source).toBe('animation')
    expect(payload.card_animation).toBe('aurora')
  })
})
