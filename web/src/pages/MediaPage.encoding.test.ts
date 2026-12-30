import { beforeEach, describe, expect, it, vi } from 'vitest'
import { config, flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import { createMemoryHistory, createRouter } from 'vue-router'
import en from '@/i18n/locales/en.json'
import { getEncodingCatalog } from '@/api/client'
import { listAdminMedia } from '@/api/media'
import EncodeMediaModal from '@/components/encoding/EncodeMediaModal.vue'
import MediaPage from './MediaPage.vue'

vi.mock('@/api/client', () => ({
  listSpaces: vi.fn().mockResolvedValue([]),
  getEncodingCatalog: vi.fn(), createEncodingPreset: vi.fn(), submitEncodingJobs: vi.fn(),
}))
vi.mock('@/api/media-metadata', () => ({
  getMediaMetadata: async () => ({ can_edit: false }),
}))
vi.mock('@/api/media-tags', () => ({
  getMediaTags: async () => ({ tags: [], rating: null, rating_options: [], can_edit: false, editable_lists: [] }),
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

  const a = 'a.mp4'
  const b = 'b.mp4'
  const both = [a, b]
  const fa = { filename: a, job_id: null, error: 'failed A' }
  const fb = { filename: b, job_id: null, error: 'failed B' }
  const okA = { filename: a, job_id: 41, error: null }
  const okB = { filename: b, job_id: 42, error: null }

  it.each([
    {
      name: 'keeps the inspected file after failure',
      sessions: [{ before: [a], events: [[fa]], after: [a] }],
    },
    {
      name: 'keeps the bulk selection when all files fail',
      sessions: [{ before: both, events: [[fa, fb]], after: both }],
    },
    {
      name: 'clears selection after mixed acceptance',
      sessions: [{ before: both, events: [[okA, fb]], after: [] }],
    },
    {
      name: 'recognizes first acceptance on retry',
      sessions: [
        { before: both, events: [[fa, fb], [okA, okB]], after: [] },
      ],
    },
    {
      name: 'clears selection after a successful subset retry',
      sessions: [
        { before: both, events: [[fa, okB], [okA]], after: [] },
      ],
    },
    {
      name: 'remembers acceptance when a subset retry fails',
      sessions: [
        { before: both, events: [[okA, fb], [fb]], after: [] },
      ],
    },
    {
      name: 'forgets previous acceptance when reopened',
      sessions: [
        { before: both, events: [[okA, okB]], after: [] },
        { before: [b], events: [], after: [b] },
      ],
    },
  ])('$name', async ({ sessions }) => {
    vi.mocked(listAdminMedia).mockResolvedValue(
      both.map(filename => ({
        ...entry, filename, url: `/media/${filename}`,
      })),
    )
    const wrapper = await render()

    const card = (name: string) =>
      wrapper.findAll('.media-card')
        .find(c => c.text().includes(name))!

    const selection = () =>
      both.filter(name =>
        card(name).classes().includes('bg-admin-accent-soft'),
      )

    try {
      for (const { before, events, after } of sessions) {
        const bulk = before.length > 1
        for (const name of before) {
          await card(name).trigger('click', { ctrlKey: bulk })
        }

        const action = bulk ? 'encode-selected-media' : 'encode-single-media'
        await wrapper.get(`[data-testid="${action}"]`).trigger('click')
        await flushPromises()

        const modal = wrapper.getComponent(EncodeMediaModal)
        expect(modal.props('filenames')).toEqual(before)

        for (const rows of events) {
          modal.vm.$emit('queued', rows)
          await flushPromises()
        }

        expect(selection()).toEqual(before)
        modal.vm.$emit('close')
        await flushPromises()

        expect(wrapper.findComponent(EncodeMediaModal).exists()).toBe(false)
        expect(selection()).toEqual(after)
      }
    } finally {
      wrapper.unmount()
    }
  })
})
