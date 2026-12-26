import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { config, flushPromises, mount, type VueWrapper } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import { createMemoryHistory, createRouter } from 'vue-router'
import en from '@/i18n/locales/en.json'
import { listSpaces } from '@/api/client'
import { getMediaConfig, getUploadUsage, listAdminMedia, uploadMedia } from '@/api/media'
import { HttpError } from '@/api/http-error'
import { filesForTwoRequests, refuseSecondUpload } from '@/api/media-upload.test-support'
import type { AdminMediaEntry, UploadUsage } from '@/api/types'
import MediaPage from './MediaPage.vue'
import type { SpaceInfo } from '@/api/types'

vi.mock('@/api/client', () => ({
  listSpaces: vi.fn().mockResolvedValue([]),
  getEncodingCatalog: vi.fn(), createEncodingPreset: vi.fn(), submitEncodingJobs: vi.fn(),
}))
vi.mock('@/api/post-lists', () => ({ listEveryReadablePost: vi.fn().mockResolvedValue([]), listEverySpacePost: vi.fn().mockResolvedValue([]) }))
vi.mock('@/api/media', () => ({
  listAdminMedia: vi.fn(), getMediaConfig: vi.fn(),
  getMediaUsage: vi.fn().mockResolvedValue([]), uploadMedia: vi.fn(), deleteMedia: vi.fn(), bulkDeleteMedia: vi.fn(), downloadMediaZip: vi.fn(), bulkMoveMedia: vi.fn(), setMediaVisibility: vi.fn(),
  getUploadUsage: vi.fn(),
}))

const GB = 1024 ** 3
const REFUSED = 'Could not upload holiday-video.mp4: your upload limit is reached, 1.9 GB of 2.0 GB used. This file is 120.0 MB.'
const local = { name: 'local', type: 'local', path_style: false, loaded: true, upload_available: true, has_access_key: false, has_secret_key: false }
const archive = { ...local, name: 'archive' }
const initialConfig = { backends: [local], default_backend: 'local', selected_upload_backend: 'local', upload_default: 'local', private_upload_default: 'local', private_upload_default_with_s3: 'local', restart_required: [], s3_available: false }
const existingFile: AdminMediaEntry = {
  filename: 'existing.png', content_type: 'image/png', size: 1024, sha256: 'existing', uploaded_at: 1,
  url: '/media/existing.png', backend: 'local', backend_kind: 'local', is_private: false,
}

afterEach(() => vi.unstubAllGlobals())

beforeEach(() => {
  vi.clearAllMocks()
  vi.mocked(uploadMedia).mockReset()
  vi.mocked(getMediaConfig).mockReset().mockResolvedValue(initialConfig)
  vi.mocked(listAdminMedia).mockResolvedValue([])
  vi.mocked(listSpaces).mockResolvedValue([])
  vi.mocked(getUploadUsage).mockResolvedValue(usage(1.2 * GB))
})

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

async function dropFile(wrapper: VueWrapper) {
  const file = new File(['x'], 'a.png', { type: 'image/png' })
  await wrapper.trigger('drop', { dataTransfer: { files: Object.assign([file], { item: () => file }) } })
  await flushPromises()
}

/** The upload panel, found by its title. */
const panel = (wrapper: VueWrapper) => wrapper.findAll('div.mb-5').find(d => d.text().startsWith('Upload files'))

describe('MediaPage upload data loading', () => {
  it('uses the server default without a picker when settings are forbidden', async () => {
    vi.mocked(getMediaConfig).mockRejectedValue(new HttpError('Settings forbidden', 403))
    vi.mocked(uploadMedia).mockRejectedValueOnce(new HttpError('The upload default is unavailable.', 409))
    const wrapper = await render()
    await openPanel(wrapper)
    expect(wrapper.text()).not.toContain('Settings forbidden')
    expect(panel(wrapper)!.text()).not.toContain('Could not load upload destinations.')
    expect(panel(wrapper)!.text()).not.toContain('Storage is unavailable.')
    expect(panel(wrapper)!.find('select').exists()).toBe(false)
    await chooseFile(wrapper)
    expect(uploadMedia).toHaveBeenCalledOnce()
    expect(uploadMedia).toHaveBeenCalledWith(expect.anything(), undefined, undefined, undefined)
    expect(wrapper.text()).toContain('The upload default is unavailable.')
    expect(getMediaConfig).toHaveBeenCalledOnce()
  })

  it('keeps the selected space on a drop without settings or catalog access', async () => {
    vi.mocked(getMediaConfig).mockRejectedValue(new HttpError('Settings forbidden', 403))
    vi.mocked(listAdminMedia).mockRejectedValue(new HttpError('Catalog forbidden', 403))
    vi.mocked(listSpaces).mockResolvedValue([
      { slug: 'news', name: 'News', space_type: 'blog', category_count: 0, visibility: 'public' },
    ])
    const wrapper = await render()
    await openPanel(wrapper)
    await panel(wrapper)!.get('select').setValue('news')
    await dropFile(wrapper)
    expect(uploadMedia).toHaveBeenCalledOnce()
    expect(uploadMedia).toHaveBeenCalledWith(expect.anything(), 'news', undefined, undefined)
  })

  it('blocks implicit uploads on a settings server error', async () => {
    vi.mocked(getMediaConfig).mockRejectedValueOnce(new HttpError('Config error', 500))
    const wrapper = await render()
    await dropFile(wrapper)
    expect(panel(wrapper)!.text()).toContain('Could not load upload destinations.')
    expect(uploadMedia).not.toHaveBeenCalled()
  })

  it('still uploads to the loaded destination after the file list fails', async () => {
    vi.mocked(listAdminMedia).mockRejectedValueOnce(new Error('Could not list media files.'))
    const wrapper = await render()
    expect(wrapper.text()).toContain('Could not list media files.')
    await openPanel(wrapper)
    expect(panel(wrapper)!.text()).not.toContain('Storage is unavailable.')
    await chooseFile(wrapper)
    expect(uploadMedia).toHaveBeenCalledWith(expect.anything(), undefined, undefined, 'local')
  })

  it('keeps the file list and distinguishes a config load failure from unavailable storage', async () => {
    vi.mocked(listAdminMedia).mockResolvedValue([existingFile])
    vi.mocked(getMediaConfig).mockRejectedValueOnce(new Error('Could not read the media config.'))
    const wrapper = await render()
    expect(wrapper.get('.media-card').text()).toContain('existing.png')
    expect(wrapper.text()).toContain('Could not read the media config.')
    await dropFile(wrapper)
    expect(panel(wrapper)!.text()).toContain('Could not load upload destinations.')
    expect(panel(wrapper)!.text()).not.toContain('Storage is unavailable.')
    expect(uploadMedia).not.toHaveBeenCalled()
  })

  it('keeps loaded files and backend options when spaces fail to load and blocks drops', async () => {
    vi.mocked(listAdminMedia).mockResolvedValue([existingFile])
    vi.mocked(getMediaConfig).mockResolvedValue({ ...initialConfig, backends: [local, archive] })
    vi.mocked(listSpaces).mockRejectedValueOnce(new Error('Could not read spaces.'))
    const wrapper = await render()
    expect(wrapper.get('.media-card').text()).toContain('existing.png')
    expect(wrapper.text()).toContain('Could not read spaces.')
    await dropFile(wrapper)
    expect(panel(wrapper)!.findAll('select option').map(option => option.text())).toEqual(['Default (local)', 'archive'])
    expect(panel(wrapper)!.text()).toContain('Could not load spaces.')
    expect(panel(wrapper)!.text()).not.toContain('Storage is unavailable.')
    expect(panel(wrapper)!.findAll('button').find(button => button.text() === 'Choose files')!.attributes('disabled')).toBeDefined()
    expect(uploadMedia).not.toHaveBeenCalled()
  })
})

describe('MediaPage upload usage', () => {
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
  it('clears only a vanished backend filter when a refresh hides the backend controls', async () => {
    vi.mocked(listAdminMedia).mockResolvedValue([existingFile, { ...existingFile, filename: 'other.png' }])
    vi.mocked(getMediaConfig).mockResolvedValueOnce({ ...initialConfig, backends: [local, archive] })
    vi.mocked(uploadMedia).mockRejectedValueOnce(new HttpError('Destination changed', 409))
    const wrapper = await render()
    await wrapper.get('input[placeholder="Search files..."]').setValue('existing')
    await wrapper.findAll('button').find(button => button.text().startsWith('archive'))!.trigger('click')
    expect(wrapper.find('.media-card').exists()).toBe(false)
    await dropFile(wrapper)
    expect(wrapper.findAll('.media-card')).toHaveLength(1)
    expect(wrapper.get('.media-card').text()).toContain('existing.png')
  })

  it('names the upload default and offers other eligible backends', async () => {
    vi.mocked(getMediaConfig).mockResolvedValue({
      ...initialConfig, backends: [local, archive, { ...archive, name: 'pending', upload_available: false }],
      upload_default: 'archive', selected_upload_backend: 'archive',
    })
    const wrapper = await render()
    await openPanel(wrapper)
    const options = panel(wrapper)!.findAll('select option').map(o => o.text())
    expect(options).toEqual(['Default (archive)', 'local'])
    await chooseFile(wrapper)
    expect(uploadMedia).toHaveBeenCalledWith(expect.anything(), undefined, undefined, 'archive')
  })

  it('follows the default of the chosen space until a storage is picked', async () => {
    const cold = { ...local, name: 'cold', type: 's3' }
    vi.mocked(getMediaConfig).mockResolvedValue({
      ...initialConfig, backends: [cold, local], upload_default: 'cold', selected_upload_backend: 'cold',
    })
    vi.mocked(uploadMedia).mockResolvedValue([])
    vi.mocked(listSpaces).mockResolvedValue([
      { slug: 'news', name: 'News', space_type: 'blog', category_count: 0, visibility: 'public' },
      { slug: 'vault', name: 'Vault', space_type: 'blog', category_count: 0, visibility: 'private' },
    ])
    const wrapper = await render()
    await openPanel(wrapper)
    const selects = () => panel(wrapper)!.findAll('select')
    const warning = 'These files can be opened by anyone on the internet with the link.'
    const defaultValue = () => selects()[1]!.findAll('option').find(o => o.text().startsWith('Default'))!.element.value

    const options = { vault: ['Default (local)', 'cold (S3)'], news: ['Default (cold (S3))', 'local'] }
    for (const [space, storage] of [['vault', 'local'], ['news', 'cold']] as const) {
      await selects()[0]!.setValue(space)
      expect(defaultValue()).toBe(storage)
      expect(selects()[1]!.findAll('option').map(o => o.text())).toEqual(options[space])
      expect(panel(wrapper)!.text()).not.toContain(warning)
      await dropFile(wrapper)
      expect(uploadMedia).toHaveBeenLastCalledWith(expect.anything(), space, undefined, storage)
    }

    await selects()[0]!.setValue('vault')
    await selects()[1]!.setValue('cold')
    expect(panel(wrapper)!.text()).toContain(warning)
    await dropFile(wrapper)
    expect(uploadMedia).toHaveBeenLastCalledWith(expect.anything(), 'vault', 'cold', undefined)
  })

  it('requires a storage choice when a private space has no default', async () => {
    const cold = { ...local, name: 'cold', type: 's3' }
    vi.mocked(getMediaConfig).mockResolvedValue({
      ...initialConfig, backends: [cold], upload_default: 'cold', selected_upload_backend: 'cold', private_upload_default: null, private_upload_default_with_s3: null,
    })
    vi.mocked(listSpaces).mockResolvedValue([
      { slug: 'vault', name: 'Vault', space_type: 'blog', category_count: 0, visibility: 'private' },
    ])
    const wrapper = await render()
    await openPanel(wrapper)
    await panel(wrapper)!.get('select').setValue('vault')
    await dropFile(wrapper)
    expect(uploadMedia).not.toHaveBeenCalled()
    await panel(wrapper)!.findAll('select')[1]!.setValue('cold')
    await dropFile(wrapper)
    expect(uploadMedia).toHaveBeenCalledWith(expect.anything(), 'vault', 'cold', undefined)
  })

  it('requires an explicit selection when only one destination is usable and the default is missing', async () => {
    vi.mocked(getMediaConfig).mockResolvedValue({ ...initialConfig, backends: [archive], upload_default: null })
    const wrapper = await render()
    await dropFile(wrapper)
    expect(uploadMedia).not.toHaveBeenCalled()
    const p = panel(wrapper)!
    expect(p.get('select').element.value).toBe('')
    expect(p.findAll('option').map(o => o.text())).toEqual(['Select backend', 'archive'])
    const choose = p.findAll('button').find(b => b.text() === 'Choose files')!
    expect(choose.attributes('disabled')).toBeDefined()
    await chooseFile(wrapper)
    expect(uploadMedia).not.toHaveBeenCalled()
    await p.get('select').setValue('archive')
    await dropFile(wrapper)
    expect(uploadMedia).toHaveBeenCalledOnce()
    expect(uploadMedia).toHaveBeenCalledWith(expect.anything(), undefined, 'archive', undefined)
  })

  it('reports unavailable storage and refuses file choice and drops with zero usable destinations', async () => {
    vi.mocked(getMediaConfig).mockResolvedValue({ ...initialConfig, backends: [{ ...local, upload_available: false }], upload_default: null })
    const wrapper = await render()
    await openPanel(wrapper)
    const p = panel(wrapper)!
    expect(p.text()).toContain('Storage is unavailable. Contact an administrator.')
    expect(p.find('select').exists()).toBe(false)
    expect(p.findAll('button').find(b => b.text() === 'Choose files')!.attributes('disabled')).toBeDefined()
    await chooseFile(wrapper)
    await dropFile(wrapper)
    expect(uploadMedia).not.toHaveBeenCalled()
  })

  it('refreshes the stale default after a conflict and waits for a new file choice', async () => {
    const both = { ...initialConfig, backends: [local, archive] }
    vi.mocked(getMediaConfig).mockResolvedValueOnce(both).mockResolvedValueOnce({
      ...both, upload_default: 'archive', selected_upload_backend: 'archive',
    })
    vi.mocked(uploadMedia).mockRejectedValueOnce(new HttpError('The upload default changed.', 409))
    const wrapper = await render()
    await dropFile(wrapper)
    expect(uploadMedia).toHaveBeenCalledOnce()
    expect(uploadMedia).toHaveBeenLastCalledWith(expect.anything(), undefined, undefined, 'local')
    expect(getMediaConfig).toHaveBeenCalledTimes(2)
    const p = panel(wrapper)!
    expect(p.text()).toContain('Default storage changed. Check the backend and choose your files again.')
    expect(p.findAll('select option').map(o => o.text())).toEqual(['Default (archive)', 'local'])
    await chooseFile(wrapper)
    expect(uploadMedia).toHaveBeenCalledTimes(2)
    expect(uploadMedia).toHaveBeenLastCalledWith(expect.anything(), undefined, undefined, 'archive')
  })

  it('lists the files stored before a later request was refused for a changed default', async () => {
    const { uploadMedia: send } = await vi.importActual<typeof import('@/api/media')>('@/api/media')
    vi.mocked(uploadMedia).mockImplementationOnce(send)
    refuseSecondUpload([{ name: 'first.png', url: '/media/first.png', size: 1 }], 'The upload default changed.', 409)
    const both = { ...initialConfig, backends: [local, archive] }
    vi.mocked(getMediaConfig).mockResolvedValueOnce(both).mockResolvedValueOnce({ ...both, upload_default: 'archive' })
    const wrapper = await render()
    vi.mocked(listAdminMedia).mockResolvedValue([{ ...existingFile, filename: 'first.png', url: '/media/first.png' }])
    await wrapper.trigger('drop', { dataTransfer: { files: filesForTwoRequests() } })
    await flushPromises()
    expect(wrapper.text()).toContain('At least 1 of 3 files uploaded. The upload default changed.')
    expect(wrapper.text()).toContain('first.png')
    expect(panel(wrapper)!.text()).toContain('Default storage changed. Check the backend and choose your files again.')
  })

  it('keeps a still-available explicit destination and the original error after a conflict', async () => {
    const both = { ...initialConfig, backends: [local, archive] }
    vi.mocked(getMediaConfig).mockResolvedValueOnce(both).mockResolvedValueOnce(both)
    vi.mocked(uploadMedia).mockRejectedValueOnce(new HttpError('file already exists', 409))
    const wrapper = await render()
    await openPanel(wrapper)
    await panel(wrapper)!.get('select').setValue('archive')
    await chooseFile(wrapper)
    expect(uploadMedia).toHaveBeenCalledOnce()
    expect(uploadMedia).toHaveBeenLastCalledWith(expect.anything(), undefined, 'archive', undefined)
    expect(getMediaConfig).toHaveBeenCalledTimes(2)
    expect(wrapper.text()).toContain('file already exists')
    expect(wrapper.text()).not.toContain('Default storage changed.')
    expect(panel(wrapper)!.get('select').element.value).toBe('archive')
  })

  it('does not choose the available default when the explicit destination disappears', async () => {
    const both = { ...initialConfig, backends: [local, archive] }
    vi.mocked(getMediaConfig).mockResolvedValueOnce(both).mockResolvedValueOnce(initialConfig)
    vi.mocked(uploadMedia).mockRejectedValueOnce(new HttpError('Upload backend archive is unavailable.', 409))
    const wrapper = await render()
    await openPanel(wrapper)
    await panel(wrapper)!.get('select').setValue('archive')
    await chooseFile(wrapper)
    expect(uploadMedia).toHaveBeenCalledOnce()
    const p = panel(wrapper)!
    expect(p.get('select').element.value).toBe('')
    expect(p.findAll('option').map(o => o.text())).toEqual(['Select backend', 'Default (local)'])
    expect(p.findAll('button').find(b => b.text() === 'Choose files')!.attributes('disabled')).toBeDefined()
  })

  it.each(['network', 'forbidden'])('keeps uploads blocked when a refresh fails (%s)', async failure => {
    let failRefresh!: (reason: Error) => void
    vi.mocked(getMediaConfig).mockResolvedValueOnce(initialConfig)
      .mockReturnValueOnce(new Promise((_, reject) => { failRefresh = reject }))
    vi.mocked(uploadMedia).mockRejectedValueOnce(new HttpError('The upload default changed.', 409))
    const wrapper = await render()
    await openPanel(wrapper)
    await chooseFile(wrapper)
    expect(getMediaConfig).toHaveBeenCalledTimes(2)
    expect(panel(wrapper)!.text()).toContain('Refreshing upload destinations…')
    expect(panel(wrapper)!.text()).not.toContain('Could not refresh upload destinations.')
    expect(panel(wrapper)!.findAll('button').find(button => button.text() === 'Choose files')!.attributes('disabled')).toBeDefined()
    failRefresh(failure === 'forbidden' ? new HttpError('Settings forbidden', 403) : new Error('Could not reload media config.'))
    await flushPromises()
    expect(panel(wrapper)!.text()).toContain('Could not refresh upload destinations.')
    expect(wrapper.text()).toContain('The upload default changed.')
    await dropFile(wrapper)
    expect(uploadMedia).toHaveBeenCalledOnce()
  })

  it.each([true, false])('refreshes for HTTP 400 only if the upload used an explicit destination (explicit: %s)', async explicit => {
    const both = { ...initialConfig, backends: [local, archive] }
    vi.mocked(getMediaConfig).mockResolvedValueOnce(both).mockResolvedValue(initialConfig)
    const message = explicit ? "Unknown backend: 'archive'" : 'Invalid upload.'
    vi.mocked(uploadMedia).mockRejectedValueOnce(new HttpError(message, 400))
    const wrapper = await render()
    await openPanel(wrapper)
    if (explicit) await panel(wrapper)!.get('select').setValue('archive')
    await chooseFile(wrapper)
    expect(uploadMedia).toHaveBeenCalledOnce()
    expect(wrapper.text()).toContain(message)
    expect(getMediaConfig).toHaveBeenCalledTimes(explicit ? 2 : 1)
    if (explicit) {
      expect(panel(wrapper)!.get('select').element.value).toBe('')
      expect(panel(wrapper)!.findAll('button').find(button => button.text() === 'Choose files')!.attributes('disabled')).toBeDefined()
    }
  })
})

describe('MediaPage storage choice', () => {
  const cold = { ...local, name: 'cold', type: 's3' }
  const space = (slug: string, name: string, visibility: 'public' | 'private') =>
    ({ slug, name, space_type: 'blog', category_count: 0, visibility })

  beforeEach(() => {
    vi.mocked(getMediaConfig).mockResolvedValue({ ...initialConfig, backends: [cold, local] })
    vi.mocked(listSpaces).mockResolvedValue([space('news', 'News', 'public'), space('vault', 'Vault', 'private')])
    vi.mocked(listAdminMedia).mockResolvedValue(
      ['news/a.png', 'vault/b.png'].map(filename => ({ ...existingFile, filename })))
    vi.mocked(uploadMedia).mockResolvedValue([])
  })

  const openTab = (wrapper: VueWrapper, name: string) =>
    wrapper.findAll('button').find(b => b.text().startsWith(name))!.trigger('click')
  const selects = (wrapper: VueWrapper) => panel(wrapper)!.findAll('select')
  async function pickS3(wrapper: VueWrapper, target: string) {
    await selects(wrapper)[0]!.setValue(target)
    await selects(wrapper)[1]!.setValue('cold')
  }

  it('does not use the S3 storage of a public upload for files dropped on a private space', async () => {
    const wrapper = await render()
    await openPanel(wrapper)
    await pickS3(wrapper, 'news')
    await chooseFile(wrapper)
    expect(uploadMedia).toHaveBeenLastCalledWith(expect.anything(), 'news', 'cold', undefined)
    expect(panel(wrapper)).toBeUndefined()

    await openTab(wrapper, 'Vault')
    await dropFile(wrapper)
    expect(uploadMedia).toHaveBeenCalledTimes(2)
    expect(uploadMedia).toHaveBeenLastCalledWith(expect.anything(), 'vault', undefined, 'local')
  })

  it('clears the choice when the space changes in the open panel', async () => {
    const wrapper = await render()
    await openPanel(wrapper)
    await pickS3(wrapper, 'news')
    await selects(wrapper)[0]!.setValue('vault')
    expect(selects(wrapper)[1]!.element.value).toBe('local')
    await dropFile(wrapper)
    expect(uploadMedia).toHaveBeenLastCalledWith(expect.anything(), 'vault', undefined, 'local')
  })

  it('clears the choice after files dropped on the open panel are stored', async () => {
    const wrapper = await render()
    await openPanel(wrapper)
    await pickS3(wrapper, 'news')
    await dropFile(wrapper)
    expect(uploadMedia).toHaveBeenLastCalledWith(expect.anything(), 'news', 'cold', undefined)
    expect(selects(wrapper)[1]!.element.value).toBe('local')
    await dropFile(wrapper)
    expect(uploadMedia).toHaveBeenLastCalledWith(expect.anything(), 'news', undefined, 'local')
  })

  it.each(['Cancel', 'Upload'])('clears the choice when %s closes the panel', async button => {
    const wrapper = await render()
    await openTab(wrapper, 'News')
    await openPanel(wrapper)
    await selects(wrapper)[1]!.setValue('cold')
    await wrapper.findAll('button').find(b => b.text() === button)!.trigger('click')
    expect(panel(wrapper)).toBeUndefined()
    await dropFile(wrapper)
    expect(uploadMedia).toHaveBeenLastCalledWith(expect.anything(), 'news', undefined, 'local')
  })
})

describe('MediaPage upload to a space with its own storage', () => {
  const cold = { ...local, name: 'cold', type: 's3' }
  const news: SpaceInfo = { slug: 'news', name: 'News', space_type: 'blog', category_count: 0, visibility: 'public', backend_name: 'archive' }
  const vault: SpaceInfo = { slug: 'vault', name: 'Vault', space_type: 'blog', category_count: 0, visibility: 'private', backend_name: 'cold' }
  const warning = 'These files can be opened by anyone on the internet with the link.'

  beforeEach(() => {
    vi.mocked(getMediaConfig).mockResolvedValue({ ...initialConfig, backends: [local, archive, cold] })
    vi.mocked(uploadMedia).mockResolvedValue([])
  })

  async function panelFor(space: string) {
    const wrapper = await render()
    await openPanel(wrapper)
    await panel(wrapper)!.findAll('select')[0]!.setValue(space)
    return wrapper
  }
  const storage = (wrapper: VueWrapper) => panel(wrapper)!.findAll('select')[1]!

  it('shows the storage of the space, not the instance default', async () => {
    vi.mocked(listSpaces).mockResolvedValue([news, vault])
    const wrapper = await panelFor('news')
    expect(storage(wrapper).element.value).toBe('archive')
    expect(storage(wrapper).findAll('option').map(o => o.text())).toEqual(['Default (archive)', 'local', 'cold (S3)'])
    expect(panel(wrapper)!.text()).not.toContain(warning)
    await dropFile(wrapper)
    expect(uploadMedia).toHaveBeenLastCalledWith(expect.anything(), 'news', undefined, 'archive')

    await panel(wrapper)!.findAll('select')[0]!.setValue('vault')
    expect(storage(wrapper).element.value).toBe('cold')
    expect(panel(wrapper)!.text()).toContain(warning)
    await dropFile(wrapper)
    expect(uploadMedia).toHaveBeenLastCalledWith(expect.anything(), 'vault', undefined, 'cold')
  })

  it('asks for a storage when the storage of the space is not available', async () => {
    vi.mocked(listSpaces).mockResolvedValue([{ ...news, backend_name: 'gone' }])
    const wrapper = await panelFor('news')
    expect(panel(wrapper)!.text()).toContain("The storage 'gone' of this space is not available. Choose another one on the space's page.")
    await dropFile(wrapper)
    expect(uploadMedia).not.toHaveBeenCalled()
  })

  it('reads the storage of the space again after a conflict', async () => {
    vi.mocked(listSpaces).mockResolvedValueOnce([news]).mockResolvedValue([{ ...news, backend_name: 'local' }])
    vi.mocked(uploadMedia).mockRejectedValueOnce(new HttpError('The upload default changed.', 409))
    const wrapper = await panelFor('news')
    await dropFile(wrapper)
    expect(storage(wrapper).element.value).toBe('local')
    expect(panel(wrapper)!.text()).toContain('Default storage changed.')
  })
})
