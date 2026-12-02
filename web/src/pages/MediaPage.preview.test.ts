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
import { dialogCall, fakeUseDialog } from '../../test/fake-use-dialog'

// Focus, Escape and focus return are mood-web's, tested there in real browsers.
const useDialog = vi.hoisted(() => vi.fn())
vi.mock('mood-web/vue', () => ({ useDialog }))
// happy-dom has no :modal; here every rendered <dialog> stands for an open modal one.
vi.mock('@/utils/modal-dialog', () => ({ isModalDialogOpen: () => document.querySelector('dialog') !== null }))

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
const previewOpen = (wrapper: VueWrapper) => wrapper.findComponent(MediaPreviewModal).exists()
const selectedName = (wrapper: VueWrapper) => wrapper.findComponent(MediaDetailPanel).exists() ? wrapper.getComponent(MediaDetailPanel).props('selected')?.filename : undefined

beforeEach(() => {
  vi.mocked(listAdminMedia).mockResolvedValue([photo])
  useDialog.mockReset()
  useDialog.mockImplementation(fakeUseDialog(vi.fn()))
})
async function openPreview(wrapper: VueWrapper) {
  await wrapper.get('.media-card').trigger('click')
  wrapper.getComponent(MediaDetailPanel).vm.$emit('openPreview'); await flushPromises()
}

it('Escape closes an open preview first and keeps the selection, then clears the selection', async () => {
  const wrapper = await render()
  await openPreview(wrapper)
  expect(previewOpen(wrapper)).toBe(true)

  // The page leaves Escape to the open preview dialog, which asks to close.
  await escape()
  expect(previewOpen(wrapper)).toBe(true)
  expect(selectedName(wrapper)).toBe('photo.png')
  dialogCall(useDialog).options().onRequestClose?.('escape'); await flushPromises()
  expect(previewOpen(wrapper)).toBe(false)
  expect(selectedName(wrapper)).toBe('photo.png')

  await escape()
  expect(selectedName(wrapper)).toBeUndefined()
  // Selecting the file again does not bring back a preview the author closed.
  await wrapper.get('.media-card').trigger('click')
  expect(previewOpen(wrapper)).toBe(false)
  wrapper.unmount()
})

it('shows the preview as a modal <dialog> that Escape closes and a backdrop click does not', async () => {
  const wrapper = await render()
  await openPreview(wrapper)
  const preview = wrapper.getComponent(MediaPreviewModal)
  const { target, options } = dialogCall(useDialog)
  expect(target.value).toBe(preview.get('dialog').element)
  // The preview fills the viewport; a click beside the file closes it instead.
  expect(options()).toMatchObject({ dismissible: true, closeOnBackdrop: false })
  wrapper.unmount()
})

it('closes the preview from its named close button and from a click beside the file', async () => {
  const wrapper = await render()
  await openPreview(wrapper)
  await wrapper.getComponent(MediaPreviewModal).get('button[aria-label="Close"]').trigger('click')
  expect(previewOpen(wrapper)).toBe(false)
  wrapper.getComponent(MediaDetailPanel).vm.$emit('openPreview'); await flushPromises()
  await wrapper.getComponent(MediaPreviewModal).get('[data-preview-viewport]').trigger('click')
  expect(previewOpen(wrapper)).toBe(false)
  wrapper.unmount()
})

it('closes the preview when the browser closes it on its own', async () => {
  const wrapper = await render()
  await openPreview(wrapper)
  dialogCall(useDialog).options().onClose?.('escape'); await flushPromises()
  expect(previewOpen(wrapper)).toBe(false)
  expect(selectedName(wrapper)).toBe('photo.png')
  wrapper.unmount()
})
