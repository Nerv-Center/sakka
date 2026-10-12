import { beforeEach, describe, expect, it, vi } from 'vitest'
import { config, flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import { deleteEncodingPreset, getEncodingCatalog, updateEncodingPreset } from '@/api/client'
import EncodingPresets from './EncodingPresets.vue'

vi.mock('@/api/client', () => ({
  getEncodingCatalog: vi.fn(),
  createEncodingPreset: vi.fn(),
  updateEncodingPreset: vi.fn(),
  deleteEncodingPreset: vi.fn(),
}))

config.global.plugins = [createI18n({ legacy: false, locale: 'en', messages: { en } })]
config.global.stubs = { teleport: true }

const recipe = { version: 1, kind: 'video' as const, quality: 80, video: { normalize: true, optimize: true, crf: 23, av1: false, max_height: 0 }, blender: null }
const preset = { id: 7, name: 'Web video', revision: 3, recipe, created_at: 1, updated_at: 2 }
const catalog = {
  presets: [preset],
  templates: [{ id: 'video', name: 'Web video template', recipe }],
  defaults: { video: 7 },
  limits: { image_quality_min: 1, image_quality_max: 100, video_crf_min: 0, video_crf_max: 51, video_max_height: 8192, blender_max_frame: 10000, batch_max_files: 25 },
  input_extensions: { avif: ['jpg'], jxl: ['jpg'], video: ['mp4'], blender: ['blend'] },
}

describe('EncodingPresets', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    vi.mocked(getEncodingCatalog).mockResolvedValue(structuredClone(catalog) as never)
  })

  it('keeps the kind immutable while editing an existing preset', async () => {
    const wrapper = mount(EncodingPresets)
    await flushPromises()
    await wrapper.get('[data-testid="edit-preset-7"]').trigger('click')
    expect(wrapper.get('[data-testid="preset-kind"] .select-trigger').attributes('disabled')).toBeDefined()
    expect(wrapper.text()).toContain('Create a new preset to change format')
  })

  it('sends the current revision and surfaces a stale update conflict', async () => {
    vi.mocked(updateEncodingPreset).mockRejectedValue(new Error('Preset changed; reload and try again'))
    const wrapper = mount(EncodingPresets)
    await flushPromises()
    await wrapper.get('[data-testid="edit-preset-7"]').trigger('click')
    await wrapper.get('[data-testid="preset-name"]').setValue('Web video 2')
    await wrapper.get('[data-testid="save-preset"]').trigger('click')
    await flushPromises()
    expect(updateEncodingPreset).toHaveBeenCalledWith(7, { name: 'Web video 2', recipe, revision: 3 })
    expect(wrapper.text()).toContain('Preset changed; reload and try again')
  })

  it('does not offer deletion for an active default preset', async () => {
    const wrapper = mount(EncodingPresets)
    await flushPromises()
    expect(wrapper.find('[data-testid="delete-preset-7"]').exists()).toBe(false)
    expect(deleteEncodingPreset).not.toHaveBeenCalled()
  })
})
