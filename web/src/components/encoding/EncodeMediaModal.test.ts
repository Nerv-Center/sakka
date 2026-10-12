import { beforeEach, describe, expect, it, vi } from 'vitest'
import { config, flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import { createEncodingPreset, getEncodingCatalog, submitEncodingJobs } from '@/api/client'
import EncodeMediaModal from './EncodeMediaModal.vue'

vi.mock('@/api/client', () => ({
  getEncodingCatalog: vi.fn(),
  createEncodingPreset: vi.fn(),
  submitEncodingJobs: vi.fn(),
}))

config.global.plugins = [createI18n({ legacy: false, locale: 'en', messages: { en } })]
config.global.stubs = { teleport: true, RouterLink: { props: ['to'], template: '<a :href="String(to)"><slot /></a>' } }

const recipe = { version: 1, kind: 'video' as const, quality: 80, video: { normalize: true, optimize: true, crf: 23, av1: false, max_height: 0 }, blender: null }
const catalog = {
  presets: [],
  templates: [{ id: 'video', name: 'Web video', recipe }],
  defaults: {},
  limits: { image_quality_min: 1, image_quality_max: 100, video_crf_min: 0, video_crf_max: 51, video_max_height: 8192, blender_max_frame: 10000, batch_max_files: 25 },
  input_extensions: { avif: ['jpg'], jxl: ['jpg'], video: ['mp4'], blender: ['blend'] },
}

describe('EncodeMediaModal', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    vi.mocked(getEncodingCatalog).mockResolvedValue(catalog as never)
  })

  it('blocks a mixed incompatible selection instead of silently skipping files', async () => {
    const wrapper = mount(EncodeMediaModal, { props: { filenames: ['clip.mp4', 'photo.jpg'] } })
    await flushPromises()
    expect(wrapper.text()).toContain('photo.jpg')
    expect(wrapper.get('[data-testid="queue-encoding"]').attributes('disabled')).toBeDefined()
    expect(submitEncodingJobs).not.toHaveBeenCalled()
  })

  it('chooses the first recipe compatible with every selected file', async () => {
    vi.mocked(getEncodingCatalog).mockResolvedValue({
      ...catalog,
      templates: [
        { id: 'avif', name: 'AVIF', recipe: { ...recipe, kind: 'avif', video: null } },
        ...catalog.templates,
      ],
    } as never)
    vi.mocked(submitEncodingJobs).mockResolvedValue({ results: [{ filename: 'clip.mp4', job_id: 3, error: null }] } as never)
    const wrapper = mount(EncodeMediaModal, { props: { filenames: ['clip.mp4'] } })
    await flushPromises()
    await wrapper.get('[data-testid="queue-encoding"]').trigger('click')
    expect(submitEncodingJobs).toHaveBeenCalledWith(expect.objectContaining({ recipe }))
  })

  it('shows each submission result and retries only failed files', async () => {
    vi.mocked(submitEncodingJobs)
      .mockResolvedValueOnce({ results: [
        { filename: 'a.mp4', job_id: 41, error: null },
        { filename: 'b.mp4', job_id: null, error: 'queue unavailable' },
      ] } as never)
      .mockResolvedValueOnce({ results: [{ filename: 'b.mp4', job_id: 42, error: null }] } as never)
    const wrapper = mount(EncodeMediaModal, { props: { filenames: ['a.mp4', 'b.mp4'] } })
    await flushPromises()
    await wrapper.get('[data-testid="queue-encoding"]').trigger('click')
    await flushPromises()
    expect(wrapper.text()).toContain('Job 41')
    expect(wrapper.text()).toContain('queue unavailable')

    await wrapper.get('[data-testid="retry-failed-encodes"]').trigger('click')
    await flushPromises()
    expect(submitEncodingJobs).toHaveBeenLastCalledWith({ filenames: ['b.mp4'], recipe, preset: null })
    expect(wrapper.text()).toContain('Job 42')
  })

  it('saves the edited draft as a preset without changing defaults', async () => {
    vi.mocked(createEncodingPreset).mockResolvedValue({ id: 7, name: 'Mobile', revision: 1, recipe, created_at: 1, updated_at: 1 } as never)
    const wrapper = mount(EncodeMediaModal, { props: { filenames: ['clip.mp4'] } })
    await flushPromises()
    await wrapper.get('[data-testid="show-save-preset"]').trigger('click')
    await wrapper.get('[data-testid="preset-name"]').setValue('Mobile')
    await wrapper.get('[data-testid="save-preset"]').trigger('click')
    await flushPromises()
    expect(wrapper.text()).toContain('Saved as Mobile')
    expect(wrapper.emitted('catalogChanged')).toHaveLength(1)
  })

  it('freezes recipe and submission actions while saving a preset', async () => {
    let resolveSave!: (value: never) => void
    vi.mocked(createEncodingPreset).mockReturnValue(new Promise(resolve => { resolveSave = resolve }) as never)
    const wrapper = mount(EncodeMediaModal, { props: { filenames: ['clip.mp4'] } })
    await flushPromises()
    await wrapper.get('[data-testid="show-save-preset"]').trigger('click')
    await wrapper.get('[data-testid="preset-name"]').setValue('Stable')
    await wrapper.get('[data-testid="save-preset"]').trigger('click')
    expect(wrapper.get('[data-testid="queue-encoding"]').attributes('disabled')).toBeDefined()
    expect(wrapper.get('[data-testid="preset-name"]').attributes('disabled')).toBeDefined()
    resolveSave({ id: 9, name: 'Stable', revision: 1, recipe, created_at: 1, updated_at: 1 } as never)
    await flushPromises()
  })
})
