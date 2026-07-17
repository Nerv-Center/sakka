import { describe, it, expect, vi, beforeEach } from 'vitest'
import { mount, flushPromises, config } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'

config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]
import type { SpaceInfo } from '@/api/types'

vi.mock('@/api/client', () => ({
  updateSpaceSettings: vi.fn().mockResolvedValue({}),
  listRemixesForFile: vi.fn().mockResolvedValue([]),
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

// The standalone "Save presentation" button was removed in favor of the
// shared save-context footer that SettingsPanel.vue mounts (SaveFooter);
// invoking save() directly is the same call the footer's @save would make.
async function callSave(wrapper: { vm: unknown }) {
  await (wrapper.vm as { save: () => Promise<void> }).save()
}

beforeEach(() => vi.clearAllMocks())

describe('PresentationSection', () => {
  it('saves kicker label and accent color', async () => {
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

    // Kicker label and accent are always visible (no longer gated by card-display mode).
    const label = wrapper.find('[data-testid="presentation-card-label"]')
    expect(label.exists()).toBe(true)

    await label.setValue('Chapter 1')
    await wrapper.find('.accent-stub').setValue('#21bc6b')

    await callSave(wrapper)
    await flushPromises()

    expect(vi.mocked(updateSpaceSettings)).toHaveBeenCalledOnce()
    expect(vi.mocked(updateSpaceSettings)).toHaveBeenCalledWith(
      'docs',
      expect.objectContaining({
        card_label: 'Chapter 1',
        accent_color: '#21bc6b',
      }),
    )
  })

  it('persists the card source', async () => {
    const wrapper = mount(PresentationSection, {
      props: { space: makeSpace() },
      global: { stubs: { MediaPickerModal: true, RouterLink: routerLinkStub, ColorSeedInput: true } },
    })
    await flushPromises()
    await wrapper.find('[data-testid="presentation-card-source"]').setValue('og')
    await callSave(wrapper)
    await flushPromises()
    const [, payload] = vi.mocked(updateSpaceSettings).mock.calls[0]!
    expect(payload.card_source).toBe('og')
  })

  it('persists the chosen card animation', async () => {
    const wrapper = mount(PresentationSection, {
      props: { space: makeSpace() },
      global: { stubs: { MediaPickerModal: true, RouterLink: routerLinkStub, ColorSeedInput: true } },
    })
    await flushPromises()
    await wrapper.find('[data-testid="presentation-card-source"]').setValue('animation')
    await flushPromises()
    await wrapper.find('.fx-tile.fx-aurora').trigger('click')
    await callSave(wrapper)
    await flushPromises()
    const [, payload] = vi.mocked(updateSpaceSettings).mock.calls[0]!
    expect(payload.card_source).toBe('animation')
    expect(payload.card_animation).toBe('aurora')
  })
})
