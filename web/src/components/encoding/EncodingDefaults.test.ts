import { beforeEach, describe, expect, it, vi } from 'vitest'
import { config, flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import { getEncodingCatalog, updateEncodingDefault } from '@/api/client'
import EncodingDefaults from './EncodingDefaults.vue'
import SearchSelect from '@/components/ui/SearchSelect.vue'

vi.mock('@/api/client', () => ({ getEncodingCatalog: vi.fn(), updateEncodingDefault: vi.fn() }))
config.global.plugins = [createI18n({ legacy: false, locale: 'en', messages: { en } })]
config.global.stubs = { RouterLink: { template: '<a><slot /></a>' } }

const videoRecipe = { version: 1, kind: 'video' as const, quality: 80, video: { normalize: true, optimize: true, crf: 23, av1: false, max_height: 0 }, blender: null }
const catalog = {
  presets: [{ id: 7, name: 'Web video', revision: 1, recipe: videoRecipe, created_at: 1, updated_at: 1 }],
  templates: [], defaults: { video: 7 },
  limits: { image_quality_min: 1, image_quality_max: 100, video_crf_min: 0, video_crf_max: 51, video_max_height: 8192, blender_max_frame: 10000, batch_max_files: 25 },
  input_extensions: { avif: ['jpg'], jxl: ['jpg'], video: ['mp4'], blender: ['blend'] },
}

describe('EncodingDefaults', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    vi.mocked(getEncodingCatalog).mockResolvedValue(catalog as never)
    vi.mocked(updateEncodingDefault).mockResolvedValue({ ...catalog, defaults: {} } as never)
  })

  it('emits loaded defaults so Media settings can hide overridden custom fields', async () => {
    const wrapper = mount(EncodingDefaults)
    await flushPromises()
    expect(wrapper.emitted('defaultsChanged')?.[0]).toEqual([{ video: 7 }])
  })

  it('clears a preset default back to custom settings', async () => {
    const wrapper = mount(EncodingDefaults)
    await flushPromises()
    const videoSelect = wrapper.findAllComponents(SearchSelect).find(item => item.attributes('data-kind') === 'video')!
    videoSelect.vm.$emit('update:modelValue', '')
    await flushPromises()
    expect(updateEncodingDefault).toHaveBeenCalledWith({ kind: 'video', preset_id: null })
    expect(wrapper.emitted('defaultsChanged')?.at(-1)).toEqual([{}])
  })

  it('names the settings an unset default falls back to', async () => {
    const wrapper = mount(EncodingDefaults)
    await flushPromises()
    const firstOption = (kind: string) => {
      const select = wrapper.findAllComponents(SearchSelect).find(item => item.attributes('data-kind') === kind)!
      return (select.props('options') as { name: string; slug: string }[])[0]
    }
    expect(firstOption('avif')).toEqual({ name: 'Image conversion settings', slug: '' })
    expect(firstOption('jxl')).toEqual({ name: 'Image conversion settings', slug: '' })
    expect(firstOption('video')).toEqual({ name: 'Video transcoding settings', slug: '' })
    expect(wrapper.text()).toContain('Automatic JPEG XL')
  })
})
