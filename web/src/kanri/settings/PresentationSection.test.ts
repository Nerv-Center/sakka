import { describe, it, expect, vi, beforeEach } from 'vitest'
import { mount, flushPromises, config } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'

config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]
import type { SpaceInfo } from '@/api/types'

vi.mock('@/api/client', () => ({
  updateSpaceSettings: vi.fn().mockResolvedValue({}),
  listRemixesForFile: vi.fn().mockResolvedValue([]),
  getSpace: vi.fn(),
}))

import { getSpace, updateSpaceSettings } from '@/api/client'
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

// useSettingsSave registers `load` itself as PresentationSection's discardFn
// (see the doc comment on load() in PresentationSection.vue) — re-invoking it
// directly is the same call the shared footer's Discard button makes.
async function callDiscard(wrapper: { vm: unknown }) {
  await (wrapper.vm as { load: () => Promise<void> }).load()
}

beforeEach(() => {
  vi.clearAllMocks()
  // load()'s server-truth source — give it a sensible default so mount-time
  // load() never awaits an unresolved mock; tests that care about the
  // fetched value override this before mounting.
  vi.mocked(getSpace).mockResolvedValue(makeSpace())
})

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

  // Regression: SpaceView fetches its `space` prop once and never refreshes
  // it after a save (see SpaceView.vue's :key comment) — so a load() that
  // trusted props.space made Discard revert past the last save, back to
  // whatever was on screen at mount time. load() must instead re-fetch the
  // authoritative row via getSpace(), the same call SettingsSurface.load()
  // makes, so Discard's baseline is the last-saved server state.
  it('discard reverts to the freshly-fetched server value, not the stale mount prop', async () => {
    vi.mocked(getSpace).mockResolvedValue(makeSpace({ card_label: 'Saved-Value' }))

    const wrapper = mount(PresentationSection, {
      props: { space: makeSpace({ card_label: 'Stale-Prop-Value' }) },
      global: { stubs: { MediaPickerModal: true, RouterLink: routerLinkStub, ColorSeedInput: true } },
    })
    await flushPromises()

    // User edits the kicker label (dirty), then discards.
    const label = wrapper.find('[data-testid="presentation-card-label"]')
    await label.setValue('Edited-But-Not-Saved')
    await callDiscard(wrapper)
    await flushPromises()

    // Discard must land on the fetched server truth (getSpace's response),
    // not the stale space prop SpaceView never refreshes after a save.
    expect((label.element as HTMLInputElement).value).toBe('Saved-Value')
    expect((label.element as HTMLInputElement).value).not.toBe('Stale-Prop-Value')
  })
})
