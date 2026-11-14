import { beforeEach, describe, expect, it, vi } from 'vitest'
import { config, flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import { createMemoryHistory, createRouter } from 'vue-router'
import en from '@/i18n/locales/en.json'
import { getEncodingCatalog } from '@/api/client'
import { listAdminMedia } from '@/api/media'
import MediaPage from './MediaPage.vue'

vi.mock('@/api/client', () => ({
  listSpaces: vi.fn().mockResolvedValue([]),
  getEncodingCatalog: vi.fn(), createEncodingPreset: vi.fn(), submitEncodingJobs: vi.fn(),
}))
vi.mock('@/api/media', () => ({
  listAdminMedia: vi.fn(), getMediaConfig: vi.fn().mockResolvedValue({ backends: [{ name: 'local', type: 'local', path_style: false }], default_backend: 'local', s3_available: false }),
  getMediaUsage: vi.fn().mockResolvedValue([]), uploadMedia: vi.fn(), deleteMedia: vi.fn(), bulkDeleteMedia: vi.fn(), downloadMediaZip: vi.fn(), bulkMoveMedia: vi.fn(), setMediaVisibility: vi.fn(),
}))

const entry = { filename: 'clip.mp4', content_type: 'video/mp4', size: 100, sha256: 'abc', uploaded_at: 1, uploaded_by: 1, uploaded_by_name: 'admin', url: '/media/clip.mp4', backend: 'local', backend_kind: 'local' as const, is_private: false }
const recipe = { version: 1, kind: 'video' as const, quality: 80, video: { normalize: true, optimize: true, crf: 23, av1: false, max_height: 0 }, blender: null }

describe('MediaPage encoding actions', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    vi.mocked(listAdminMedia).mockResolvedValue([entry])
    vi.mocked(getEncodingCatalog).mockResolvedValue({ presets: [], templates: [{ id: 'video', name: 'Web video', recipe }], defaults: {}, limits: { image_quality_min: 1, image_quality_max: 100, video_crf_min: 0, video_crf_max: 51, video_max_height: 8192, blender_max_frame: 10000, batch_max_files: 25 }, input_extensions: { avif: ['jpg'], jxl: ['jpg'], video: ['mp4'], blender: ['blend'] } } as never)
  })

  async function render() {
    const router = createRouter({ history: createMemoryHistory(), routes: [{ path: '/admin/media', component: MediaPage }, { path: '/admin/baitai', component: { template: '<div />' } }] })
    await router.push('/admin/media')
    await router.isReady()
    config.global.plugins = [createI18n({ legacy: false, locale: 'en', messages: { en } }), router]
    config.global.stubs = { teleport: true }
    const wrapper = mount(MediaPage)
    await flushPromises()
    return wrapper
  }

  it('counts one file in the singular', async () => {
    const wrapper = await render()
    expect(wrapper.text()).toContain('1 file, ')
    expect(wrapper.text()).not.toContain('1 files')
  })

  it('opens encoding for the inspected single file', async () => {
    const wrapper = await render()
    await wrapper.get('.media-card').trigger('click')
    await wrapper.get('[data-testid="encode-single-media"]').trigger('click')
    await flushPromises()
    expect(wrapper.text()).toContain('Encode media')
    expect(wrapper.text()).toContain('clip.mp4')
  })

  it('opens encoding from the selected-file bulk action', async () => {
    const wrapper = await render()
    await wrapper.get('.media-card').trigger('click', { ctrlKey: true })
    await wrapper.get('[data-testid="encode-selected-media"]').trigger('click')
    await flushPromises()
    expect(wrapper.text()).toContain('1 selected file')
    expect(wrapper.text()).toContain('clip.mp4')
  })
})
