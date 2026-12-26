import { beforeEach, describe, expect, it, vi } from 'vitest'
import { config, flushPromises, mount, type VueWrapper } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import { createMemoryHistory, createRouter } from 'vue-router'
import en from '@/i18n/locales/en.json'
import { HttpError } from '@/api/http-error'
import { bulkDeleteMedia, bulkMoveMedia, listAdminMedia } from '@/api/media'
import type { AdminMediaEntry } from '@/api/types'
import MediaPage from './MediaPage.vue'

const files: AdminMediaEntry[] = [
  {
    filename: 'a.png', content_type: 'image/png', size: 10, sha256: 'a', uploaded_at: 1,
    url: '/media/a.png', backend: 'local', backend_kind: 'local', is_private: false,
  },
  {
    filename: 'b.png', content_type: 'image/png', size: 20, sha256: 'b', uploaded_at: 2,
    url: '/media/b.png', backend: 'local', backend_kind: 'local', is_private: false,
  },
]

vi.mock('@/api/client', () => ({
  listSpaces: vi.fn().mockResolvedValue([{ slug: 'news', name: 'News', space_type: 'blog', visibility: 'public', category_count: 0 }]),
  getEncodingCatalog: vi.fn(), createEncodingPreset: vi.fn(), submitEncodingJobs: vi.fn(),
}))
vi.mock('@/api/post-lists', () => ({ listEveryReadablePost: vi.fn().mockResolvedValue([]), listEverySpacePost: vi.fn().mockResolvedValue([]) }))
vi.mock('@/api/media', () => ({
  listAdminMedia: vi.fn(),
  getMediaConfig: vi.fn().mockResolvedValue({ backends: [{ name: 'local', type: 'local', path_style: false }], default_backend: 'local', s3_available: false }),
  getMediaUsage: vi.fn().mockResolvedValue([]), uploadMedia: vi.fn(), deleteMedia: vi.fn(), bulkDeleteMedia: vi.fn(), downloadMediaZip: vi.fn(), bulkMoveMedia: vi.fn(), setMediaVisibility: vi.fn(),
}))

async function render() {
  const router = createRouter({ history: createMemoryHistory(), routes: [{ path: '/admin/media', component: MediaPage }] })
  await router.push('/admin/media')
  await router.isReady()
  config.global.plugins = [createI18n({ legacy: false, locale: 'en', messages: { en } }), router]
  config.global.stubs = { teleport: true }
  const wrapper = mount(MediaPage)
  await flushPromises()
  return wrapper
}

async function selectBoth(wrapper: VueWrapper) {
  const cards = wrapper.findAll('.media-card')
  await cards[0]!.trigger('click', { ctrlKey: true })
  await cards[1]!.trigger('click', { ctrlKey: true })
}

describe('MediaPage batch errors', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    vi.mocked(listAdminMedia).mockResolvedValue(files)
  })

  it('reloads the file list when a bulk move fails', async () => {
    const wrapper = await render()
    vi.mocked(bulkMoveMedia).mockRejectedValue(new HttpError('1 file could not be moved: x', 409))
    await selectBoth(wrapper)
    await wrapper.findAll('button').find(button => button.text().trim() === 'Move to...')!.trigger('click')
    await wrapper.find('dialog select').setValue('news')
    await wrapper.find('dialog .btn-primary').trigger('click')
    await flushPromises()

    expect(wrapper.text()).toContain('1 file could not be moved: x')
    expect(listAdminMedia).toHaveBeenCalledTimes(2)
    wrapper.unmount()
  })

  it.each(['one', 'several'] as const)('says in the dialog why %s could not be moved, until it is closed', async count => {
    const wrapper = await render()
    const refusal = 'A post that uses this file is being published. Try again in a moment.'
    let refuse!: () => void
    vi.mocked(bulkMoveMedia).mockReturnValueOnce(new Promise((_, reject) => { refuse = () => reject(new HttpError(refusal, 409)) }))
    if (count === 'several') await selectBoth(wrapper)
    else await wrapper.findAll('.media-card')[0]!.trigger('click')
    const open = () => wrapper.findAll('button')
      .find(button => ['Move to...', 'Move'].includes(button.text().trim()))!.trigger('click')
    await open()
    expect(wrapper.find('dialog [role="alert"]').exists()).toBe(false)
    await wrapper.get('dialog .btn-primary').trigger('click')
    // Closed while the move runs, the dialog could not show the reason any more.
    const close = () => wrapper.get<HTMLButtonElement>('dialog [aria-label="Close"]').element
    expect(close().disabled).toBe(true)
    refuse()
    await flushPromises()
    expect(wrapper.get('dialog [role="alert"]').text()).toBe(refusal)
    expect(close().disabled).toBe(false)
    await wrapper.get('dialog .btn-secondary').trigger('click')
    expect(wrapper.find('dialog').exists()).toBe(false)
    await open()
    expect(wrapper.get('dialog').find('[role="alert"]').exists()).toBe(false)
    wrapper.unmount()
  })

  it('reloads the file list when a bulk delete fails', async () => {
    const wrapper = await render()
    vi.mocked(bulkDeleteMedia).mockRejectedValue(new HttpError('1 file could not be deleted: x', 500))
    await selectBoth(wrapper)
    await wrapper.findAll('button').find(button => button.text().trim() === 'Delete 2')!.trigger('click')
    await wrapper.get('[data-testid="confirm-modal-confirm"]').trigger('click')
    await flushPromises()

    expect(wrapper.text()).toContain('1 file could not be deleted: x')
    expect(listAdminMedia).toHaveBeenCalledTimes(2)
    wrapper.unmount()
  })
})
