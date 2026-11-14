import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { config, flushPromises, mount, RouterLinkStub } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import { getEncodingCatalog, getInstanceSettings, patchInstanceSettings } from '@/api/client'
import { getMediaConfig } from '@/api/media'
import NumberStepper from '@/components/ui/NumberStepper.vue'
import RangeSlider from '@/components/ui/RangeSlider.vue'
import MediaSettings from './MediaSettings.vue'
config.global.plugins = [createI18n({ legacy: false, locale: 'en', messages: { en } })]
config.global.stubs.RouterLink = RouterLinkStub
vi.mock('@/api/client', () => ({
  getInstanceSettings: vi.fn(), patchInstanceSettings: vi.fn(), patchUserSettings: vi.fn(), patchSpaceSettings: vi.fn(), lastRestartRequired: { value: [] },
  getEncodingCatalog: vi.fn(), updateEncodingDefault: vi.fn(),
}))
vi.mock('@/api/media', () => ({
  getMediaConfig: vi.fn(), upsertBackendConfig: vi.fn(), deleteBackendConfig: vi.fn(), migrateMedia: vi.fn(),
}))
const VALUES = { 'media.convert.webp': true, 'media.convert.avif': false, 'media.convert.jxl': false, 'media.convert.quality': 80, 'media.convert.video_thumbnails': true, 'media.convert.video.normalize': true, 'media.convert.video.optimize': true, 'media.convert.video.crf': 23, 'media.convert.video.av1': false, 'media.convert.video.max_height': 0 }
const MEDIA = { backends: [{ name: 'local', type: 'local', path_style: false }], default_backend: 'local', s3_available: false }
const ENCODING = { presets: [{ id: 7, name: 'Web video', revision: 1, recipe: { version: 1, kind: 'video', quality: 80, video: { normalize: true, optimize: true, crf: 23, av1: false, max_height: 0 }, blender: null }, created_at: 1, updated_at: 1 }], templates: [], defaults: {}, limits: { image_quality_min: 1, image_quality_max: 100, video_crf_min: 0, video_crf_max: 51, video_max_height: 8192, blender_max_frame: 10000, batch_max_files: 25 }, input_extensions: { avif: ['jpg'], jxl: ['jpg'], video: ['mp4'], blender: ['blend'] } }
beforeEach(() => {
  vi.clearAllMocks()
  vi.spyOn(console, 'warn')
  vi.mocked(getInstanceSettings).mockResolvedValue({ values: VALUES, secrets_set: {} })
  vi.mocked(getMediaConfig).mockResolvedValue(MEDIA as never)
  vi.mocked(getEncodingCatalog).mockResolvedValue(ENCODING as never)
  vi.mocked(patchInstanceSettings).mockResolvedValue({ values: VALUES, restart_required: [] })
})
afterEach(() => {
  try {
    expect(vi.mocked(console.warn).mock.calls.filter(([message]) => /Failed to resolve component: router-?link/i.test(String(message)))).toEqual([])
  } finally { vi.restoreAllMocks() }
})
describe('MediaSettings', () => {
  it('renders all conversion rows and keeps backend actions', async () => {
    const w = mount(MediaSettings); await flushPromises()
    for (const key of Object.keys(VALUES)) expect(w.find(`[data-setting-id="${key}"]`).exists(), key).toBe(true)
    expect(w.text()).toContain('local')
  })
  it('commits AVIF immediately', async () => {
    const w = mount(MediaSettings); await flushPromises()
    await w.get('[data-setting-id="media.convert.avif"] [role="switch"]').trigger('click'); await flushPromises()
    expect(patchInstanceSettings).toHaveBeenCalledWith({ 'media.convert.avif': true })
  })
  it('commits image quality on release, not while dragging', async () => {
    const w = mount(MediaSettings); await flushPromises()
    vi.mocked(patchInstanceSettings).mockClear()
    const slider = w.get('[data-setting-id="media.convert.quality"] input[type="range"]')
    ;(slider.element as HTMLInputElement).value = '70'
    await slider.trigger('input'); await flushPromises()
    expect(patchInstanceSettings).not.toHaveBeenCalled()
    await slider.trigger('change'); await flushPromises()
    expect(patchInstanceSettings).toHaveBeenCalledWith({ 'media.convert.quality': 70 })
  })
  it('preserves quality, CRF, and max-height constraints', async () => {
    const w = mount(MediaSettings); await flushPromises()
    expect(w.get('[data-setting-id="media.convert.quality"]').findComponent(RangeSlider).props()).toMatchObject({ min: 50, max: 100, step: 5 })
    expect(w.get('[data-setting-id="media.convert.video.crf"]').findComponent(RangeSlider).props()).toMatchObject({ min: 0, max: 51, step: 1 })
    expect(w.get('[data-setting-id="media.convert.video.max_height"]').findComponent(NumberStepper).props()).toMatchObject({ min: 0, max: 4320 })
  })
  it('uses the AV1 CRF ceiling after AV1 commits', async () => {
    const w = mount(MediaSettings); await flushPromises()
    await w.get('[data-setting-id="media.convert.video.av1"] [role="switch"]').trigger('click'); await flushPromises()
    expect(w.get('[data-setting-id="media.convert.video.crf"]').findComponent(RangeSlider).props('max')).toBe(63)
  })
  it('hides custom video controls while a video preset is the automatic default', async () => {
    vi.mocked(getEncodingCatalog).mockResolvedValue({ ...ENCODING, defaults: { video: 7 } } as never)
    const w = mount(MediaSettings); await flushPromises()
    expect(w.find('[data-setting-id="media.convert.video.av1"]').exists()).toBe(false)
    expect(w.find('[data-setting-id="media.convert.video_thumbnails"]').exists()).toBe(true)
  })
  it('keeps WebP quality visible when AVIF uses an automatic preset', async () => {
    vi.mocked(getEncodingCatalog).mockResolvedValue({ ...ENCODING, defaults: { avif: 7 } } as never)
    const w = mount(MediaSettings); await flushPromises()
    expect(w.find('[data-setting-id="media.convert.quality"]').exists()).toBe(true)
    expect(w.text()).toContain('WebP quality')
    expect(w.text()).toContain('AVIF uses the selected encoding preset')
  })
})
