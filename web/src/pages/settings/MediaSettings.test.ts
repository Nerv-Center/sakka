import { describe, it, expect, vi, beforeEach } from 'vitest'
import { mount, flushPromises, config } from '@vue/test-utils'
import { defineComponent, h } from 'vue'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]

// provideSettingsSave registers an onBeforeRouteLeave guard; no router in unit
// mount, so stub it to a no-op.
vi.mock('vue-router', () => ({ onBeforeRouteLeave: () => {} }))
vi.mock('@/api/client', () => ({
  getSettings: vi.fn(),
  getMediaConfig: vi.fn(),
  updateSettings: vi.fn(),
  upsertBackendConfig: vi.fn(),
  deleteBackendConfig: vi.fn(),
  migrateMedia: vi.fn(),
}))

import { getSettings, getMediaConfig, updateSettings } from '@/api/client'
import { provideSettingsSave, type SettingsSaveContext } from '@/composables/useSettingsSave'
import MediaSettings from './MediaSettings.vue'

function makeSettings(rsOverrides: Record<string, string> = {}) {
  return {
    config: {
      title: 'Test', base_url: 'http://localhost', show_license_footer: true,
      show_license_badge: true, editor: { tinymist_lsp: false },
    },
    runtime_settings: {
      'media.convert.webp': 'true',
      'media.convert.avif': 'false',
      'media.convert.jxl': 'false',
      'media.convert.quality': '80',
      'media.convert.video_thumbnails': 'true',
      'media.convert.video.normalize': 'true',
      'media.convert.video.optimize': 'true',
      'media.convert.video.crf': '23',
      'media.convert.video.av1': 'false',
      'media.convert.video.max_height': '0',
      ...rsOverrides,
    },
    themes: [],
  }
}

function makeMediaConfig() {
  return {
    backends: [{ name: 'local', type: 'local', path_style: false }],
    default_backend: 'local',
    s3_available: false,
  }
}

// Each test gets its own harness so ctx is always fresh and local.
function mountWithCtx() {
  let ctx!: SettingsSaveContext
  const Harness = defineComponent({
    setup() { ctx = provideSettingsSave(); return () => h(MediaSettings) },
  })
  const wrapper = mount(Harness, {
    global: {
      stubs: {
        RangeSlider: {
          props: ['modelValue', 'min', 'max', 'step', 'defaultValue', 'snaps'],
          emits: ['update:modelValue'],
          template: '<input data-testid="range-slider" type="range" :value="modelValue" @input="$emit(\'update:modelValue\', +$event.target.value)" />',
        },
        ToggleSwitch: {
          props: ['modelValue'],
          emits: ['update:modelValue'],
          template: '<input data-testid="toggle" type="checkbox" :checked="modelValue" @change="$emit(\'update:modelValue\', $event.target.checked)" />',
        },
        SearchSelect: true,
      },
    },
  })
  // ctx is assigned synchronously in setup before any awaits
  return { wrapper, get ctx() { return ctx } }
}

beforeEach(() => {
  vi.clearAllMocks()
  vi.mocked(getSettings).mockResolvedValue(makeSettings() as never)
  vi.mocked(getMediaConfig).mockResolvedValue(makeMediaConfig() as never)
  vi.mocked(updateSettings).mockResolvedValue(undefined as never)
})

describe('MediaSettings — video transcoding settings', () => {
  it('loads video transcoding defaults without marking dirty', async () => {
    const { ctx } = mountWithCtx()
    await flushPromises()
    expect(ctx.isDirty.value).toBe(false)
  })

  it('changing videoCrf marks dirty and includes it in the save payload', async () => {
    const { wrapper, ctx } = mountWithCtx()
    await flushPromises()
    expect(ctx.isDirty.value).toBe(false)

    // The RangeSlider stub renders an <input type="range"> with data-testid="range-slider".
    // The CRF slider is the one inside the "Video Transcoding" section.
    // There is only one RangeSlider visible (image quality is the other, but it is also stubbed).
    // We identify the CRF slider as the second range slider (index 1):
    // 0 = image quality, 1 = video CRF.
    const sliders = wrapper.findAll('[data-testid="range-slider"]')
    expect(sliders.length).toBeGreaterThanOrEqual(2)
    await sliders[1]!.setValue(28)
    await flushPromises()

    expect(ctx.isDirty.value).toBe(true)
    await ctx.save()
    expect(updateSettings).toHaveBeenCalledWith(
      expect.objectContaining({ media_convert_video_crf: 28 }),
    )
  })

  it('toggling videoAv1 marks dirty and carries it in the save payload', async () => {
    const { wrapper, ctx } = mountWithCtx()
    await flushPromises()
    expect(ctx.isDirty.value).toBe(false)

    // ToggleSwitch stubs render <input type="checkbox" data-testid="toggle">.
    // Toggle order (top-to-bottom in template):
    //   0: WebP, 1: AVIF, 2: JXL  (Image Conversion)
    //   3: Video thumbnails  (Video Processing)
    //   4: Normalize, 5: Optimize, 6: AV1  (Video Transcoding)
    const toggles = wrapper.findAll('[data-testid="toggle"]')
    expect(toggles.length).toBeGreaterThanOrEqual(7)
    await toggles[6]!.setValue(true)  // AV1 toggle
    await flushPromises()

    expect(ctx.isDirty.value).toBe(true)
    await ctx.save()
    expect(updateSettings).toHaveBeenCalledWith(
      expect.objectContaining({ media_convert_video_av1: true }),
    )
  })

  it('reads persisted video settings and stays clean on load', async () => {
    vi.mocked(getSettings).mockResolvedValue(makeSettings({
      'media.convert.video.crf': '18',
      'media.convert.video.av1': 'true',
      'media.convert.video.max_height': '1080',
    }) as never)
    const { ctx } = mountWithCtx()
    await flushPromises()
    // No changes made → not dirty
    expect(ctx.isDirty.value).toBe(false)
  })

  it('save payload includes all five video fields', async () => {
    const { wrapper, ctx } = mountWithCtx()
    await flushPromises()

    // Make it dirty by toggling normalize (toggle index 4)
    const toggles = wrapper.findAll('[data-testid="toggle"]')
    await toggles[4]!.setValue(false)  // normalize
    await flushPromises()
    expect(ctx.isDirty.value).toBe(true)

    await ctx.save()
    expect(updateSettings).toHaveBeenCalledWith(
      expect.objectContaining({
        media_convert_video_normalize: false,
        media_convert_video_optimize: true,
        media_convert_video_crf: 23,
        media_convert_video_av1: false,
        media_convert_video_max_height: 0,
      }),
    )
  })
})
