import { beforeEach, describe, expect, it, vi } from 'vitest'
import { config, flushPromises, mount, type VueWrapper } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import { createMemoryHistory, createRouter } from 'vue-router'
import en from '@/i18n/locales/en.json'
import { getMediaConfig, getUploadUsage, listAdminMedia, uploadMedia } from '@/api/media'
import type { UploadUsage } from '@/api/types'
import MediaPage from './MediaPage.vue'

vi.mock('@/api/client', () => ({
  listSpaces: vi.fn().mockResolvedValue([]),
  getEncodingCatalog: vi.fn(), createEncodingPreset: vi.fn(), submitEncodingJobs: vi.fn(),
}))
vi.mock('@/api/post-lists', () => ({ listEveryReadablePost: vi.fn().mockResolvedValue([]), listEverySpacePost: vi.fn().mockResolvedValue([]) }))
vi.mock('@/api/media', () => ({
  listAdminMedia: vi.fn(), getMediaConfig: vi.fn().mockResolvedValue({ backends: [{ name: 'local', type: 'local', path_style: false }], default_backend: 'local', s3_available: false }),
  getMediaUsage: vi.fn().mockResolvedValue([]), uploadMedia: vi.fn(), deleteMedia: vi.fn(), bulkDeleteMedia: vi.fn(), downloadMediaZip: vi.fn(), bulkMoveMedia: vi.fn(), setMediaVisibility: vi.fn(),
  getUploadUsage: vi.fn(),
}))

const GB = 1024 ** 3
const REFUSED = 'Could not upload holiday-video.mp4: your upload limit is reached, 1.9 GB of 2.0 GB used. This file is 120.0 MB.'

const usage = (used: number): UploadUsage => ({
  used_bytes: used, allowance_bytes: 2 * GB, site_used_bytes: null, site_cap_bytes: null, free_space_floor_bytes: null,
})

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

async function openPanel(wrapper: VueWrapper) {
  await wrapper.findAll('button').find(b => b.text() === 'Upload')!.trigger('click')
  await flushPromises()
}

async function chooseFile(wrapper: VueWrapper) {
  const input = wrapper.get('input[type="file"]')
  const file = new File(['x'], 'holiday-video.mp4', { type: 'video/mp4' })
  Object.defineProperty(input.element, 'files', { value: [file], configurable: true })
  await input.trigger('change')
  await flushPromises()
}

/** The upload panel, found by its title. */
const panel = (wrapper: VueWrapper) => wrapper.findAll('div.mb-5').find(d => d.text().startsWith('Upload files'))

describe('MediaPage upload usage', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    vi.mocked(listAdminMedia).mockResolvedValue([])
    vi.mocked(getUploadUsage).mockResolvedValue(usage(1.2 * GB))
  })

  it('shows the usage line at the top of the upload panel', async () => {
    const wrapper = await render()
    expect(getUploadUsage).not.toHaveBeenCalled()
    await openPanel(wrapper)
    const p = panel(wrapper)
    expect(p, 'upload panel').toBeDefined()
    expect(p!.text()).toContain('Upload filesYour uploads: 1.2 GB of 2.0 GB')
    expect(p!.find('[role="progressbar"]').exists()).toBe(true)
  })

  it('shows a refused upload in the error banner, keeps the panel open and reloads the usage', async () => {
    const wrapper = await render()
    await openPanel(wrapper)
    vi.mocked(uploadMedia).mockRejectedValue(new Error(REFUSED))
    vi.mocked(getUploadUsage).mockResolvedValue(usage(1.9 * GB))
    await chooseFile(wrapper)

    const banner = wrapper.findAll('div.mb-4').find(d => d.text().includes('Could not upload'))
    expect(banner, 'error banner').toBeDefined()
    expect(banner!.text()).toContain(REFUSED)
    expect(panel(wrapper), 'upload panel').toBeDefined()
    expect(getUploadUsage).toHaveBeenCalledTimes(2)
    expect(panel(wrapper)!.text()).toContain('Your uploads: 1.9 GB of 2.0 GB')
  })

  it('reloads the usage after a dropped upload while the panel is open', async () => {
    const wrapper = await render()
    await openPanel(wrapper)
    vi.mocked(uploadMedia).mockResolvedValue([])
    vi.mocked(getUploadUsage).mockResolvedValue(usage(1.5 * GB))
    const file = new File(['x'], 'a.png', { type: 'image/png' })
    await wrapper.trigger('drop', { dataTransfer: { files: Object.assign([file], { item: () => file }) } })
    await flushPromises()
    expect(uploadMedia).toHaveBeenCalledTimes(1)
    expect(getUploadUsage).toHaveBeenCalledTimes(2)
    expect(panel(wrapper)!.text()).toContain('Your uploads: 1.5 GB of 2.0 GB')
  })

  it('reloads the file list after a refused chosen batch', async () => {
    const wrapper = await render()
    await openPanel(wrapper)
    expect(listAdminMedia).toHaveBeenCalledTimes(1)
    vi.mocked(uploadMedia).mockRejectedValue(new Error(REFUSED))
    await chooseFile(wrapper)
    expect(listAdminMedia).toHaveBeenCalledTimes(2)
  })

  it('reloads the file list after a refused dropped batch', async () => {
    const wrapper = await render()
    expect(listAdminMedia).toHaveBeenCalledTimes(1)
    vi.mocked(uploadMedia).mockRejectedValue(new Error(REFUSED))
    const file = new File(['x'], 'a.png', { type: 'image/png' })
    await wrapper.trigger('drop', { dataTransfer: { files: Object.assign([file], { item: () => file }) } })
    await flushPromises()
    expect(listAdminMedia).toHaveBeenCalledTimes(2)
  })
})

describe('MediaPage upload backend', () => {
  it('names the instance default backend in the backend list', async () => {
    vi.mocked(listAdminMedia).mockResolvedValue([])
    vi.mocked(getUploadUsage).mockResolvedValue(usage(0))
    vi.mocked(getMediaConfig).mockResolvedValue({
      backends: [{ name: 'local', type: 'local', path_style: false }, { name: 'archive', type: 's3', path_style: false }],
      default_backend: 'local', s3_available: true,
    } as never)
    const wrapper = await render()
    await openPanel(wrapper)
    const options = panel(wrapper)!.findAll('select option').map(o => o.text())
    expect(options).toEqual(['Instance default (local)', 'archive'])
  })
})
