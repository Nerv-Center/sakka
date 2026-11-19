import { beforeEach, expect, it, vi } from 'vitest'
import { config, flushPromises, mount, type VueWrapper } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import { createMemoryHistory, createRouter } from 'vue-router'
import en from '@/i18n/locales/en.json'
import { listAdminMedia } from '@/api/media'
import type { AdminMediaEntry } from '@/api/types'
import MediaDetailPanel from '@/components/media/MediaDetailPanel.vue'
import MediaPreviewModal from '@/components/media/MediaPreviewModal.vue'
import MediaPage from './MediaPage.vue'

vi.mock('@/api/client', () => ({
  listSpaces: vi.fn().mockResolvedValue([]),
  getEncodingCatalog: vi.fn(), createEncodingPreset: vi.fn(), submitEncodingJobs: vi.fn(),
}))
vi.mock('@/api/post-lists', () => ({ listEveryReadablePost: vi.fn().mockResolvedValue([]), listEverySpacePost: vi.fn().mockResolvedValue([]) }))
vi.mock('@/api/media', () => ({
  listAdminMedia: vi.fn(), getMediaConfig: vi.fn().mockResolvedValue({ backends: [{ name: 'local', type: 'local', path_style: false }], default_backend: 'local', s3_available: false }),
  getMediaUsage: vi.fn().mockResolvedValue([]), uploadMedia: vi.fn(), deleteMedia: vi.fn(), bulkDeleteMedia: vi.fn(), downloadMediaZip: vi.fn(), bulkMoveMedia: vi.fn(), setMediaVisibility: vi.fn(),
}))

const photo: AdminMediaEntry = { filename: 'photo.png', content_type: 'image/png', size: 100, sha256: 'x', uploaded_at: 1, url: '/media/photo.png',
  backend: 'local', backend_kind: 'local', is_private: false, used_in: { count: 0, posts: [] } }

async function render() {
  const router = createRouter({ history: createMemoryHistory(), routes: [{ path: '/admin/media', component: MediaPage }] })
  await router.push('/admin/media')
  await router.isReady()
  config.global.plugins = [createI18n({ legacy: false, locale: 'en', messages: { en } }), router]
  config.global.stubs = { teleport: true }
  const wrapper = mount(MediaPage, { attachTo: document.body })
  await flushPromises()
  return wrapper
}
const escape = async () => { document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true })); await flushPromises() }
const previewOpen = (wrapper: VueWrapper) => wrapper.getComponent(MediaPreviewModal).props('open')
const selectedName = (wrapper: VueWrapper) => wrapper.findComponent(MediaDetailPanel).exists() ? wrapper.getComponent(MediaDetailPanel).props('selected')?.filename : undefined

beforeEach(() => { vi.mocked(listAdminMedia).mockResolvedValue([photo]) })

it('Escape closes an open preview first and keeps the selection, then clears the selection', async () => {
  const wrapper = await render()
  await wrapper.get('.media-card').trigger('click')
  wrapper.getComponent(MediaDetailPanel).vm.$emit('openPreview'); await flushPromises()
  expect(previewOpen(wrapper)).toBe(true)

  await escape()
  expect(previewOpen(wrapper)).toBe(false)
  expect(selectedName(wrapper)).toBe('photo.png')

  await escape()
  expect(selectedName(wrapper)).toBeUndefined()
  // Selecting the file again does not bring back a preview the author closed.
  await wrapper.get('.media-card').trigger('click')
  expect(previewOpen(wrapper)).toBe(false)
  wrapper.unmount()
})
