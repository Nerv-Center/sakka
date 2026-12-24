import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { config, flushPromises, mount, type VueWrapper } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import { getUploadUsage, uploadMedia } from '@/api/media'
import { filesForTwoRequests, refuseSecondUpload } from '@/api/media-upload.test-support'
import { getMediaMetadata } from '@/api/media-metadata'
import type { MediaEntry, UploadUsage } from '@/api/types'
import MediaBrowser from './MediaBrowser.vue'

vi.mock('@/api/media', () => ({ getUploadUsage: vi.fn(), uploadMedia: vi.fn() }))
vi.mock('@/api/media-metadata', () => ({ getMediaMetadata: vi.fn() }))

config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]

const GB = 1024 ** 3
const REFUSAL = 'Could not upload clip.mp4: your upload limit is reached, 1.9 GB of 2.0 GB used. This file is 48.2 MB.'
const usage = (fields: Partial<UploadUsage> = {}): UploadUsage => ({
  used_bytes: 0, allowance_bytes: null, site_used_bytes: null, site_cap_bytes: null, free_space_floor_bytes: null, ...fields,
})
const entry = (name: string): MediaEntry => ({ name, url: `/media/${name}`, size: 10, content_type: 'image/png' } as MediaEntry)

const mounted: VueWrapper[] = []
afterEach(() => { for (const w of mounted.splice(0)) w.unmount(); vi.unstubAllGlobals() })
async function render(space: { space?: string; uploadSpace?: string } = { space: 'blog' }) {
  const w = mount(MediaBrowser, { props: { mediaItems: [entry('blog/cat.png')], loading: false, ...space }, attachTo: document.body })
  mounted.push(w)
  await flushPromises()
  return w
}
async function choose(w: VueWrapper, files: ArrayLike<File> = [new File(['x'], 'clip.mp4', { type: 'video/mp4' })]) {
  const input = w.get('input[type="file"]')
  Object.defineProperty(input.element, 'files', { configurable: true, value: files })
  await input.trigger('change')
  await flushPromises()
}
const row = (w: VueWrapper) => w.find('.upload-usage-row')
const banner = (w: VueWrapper) => w.find('.upload-banner')

describe('MediaBrowser upload usage and refusals', () => {
  beforeEach(() => {
    vi.mocked(getUploadUsage).mockReset().mockResolvedValue(usage({ used_bytes: 1.2 * GB, allowance_bytes: 2 * GB }))
    vi.mocked(uploadMedia).mockReset()
    vi.mocked(getMediaMetadata).mockReset().mockResolvedValue({ can_edit: true })
  })

  it('shows the usage line in its own row under the header, above the space tabs', async () => {
    const w = await render()
    expect(row(w).isVisible()).toBe(true)
    expect(row(w).text()).toBe('Your uploads: 1.2 GB of 2.0 GB')
    expect(row(w).find('[role="progressbar"]').exists()).toBe(true)
    const children = [...w.element.children]
    expect(children.indexOf(row(w).element)).toBe(1)
  })

  it('shows no row when no limit applies', async () => {
    vi.mocked(getUploadUsage).mockResolvedValue(usage({ used_bytes: GB }))
    const w = await render()
    expect(row(w).isVisible()).toBe(false)
  })

  it('shows a refusal with Dismiss, reloads the usage and the list', async () => {
    vi.mocked(uploadMedia).mockRejectedValueOnce(new Error(REFUSAL))
    const w = await render()
    vi.mocked(getUploadUsage).mockResolvedValue(usage({ used_bytes: 1.9 * GB, allowance_bytes: 2 * GB }))
    await choose(w)
    expect(banner(w).text()).toBe(`${REFUSAL} Dismiss`)
    expect(w.emitted('media-changed')).toHaveLength(1)
    expect(getUploadUsage).toHaveBeenCalledTimes(2)
    expect(row(w).text()).toContain('Your uploads: 1.9 GB of 2.0 GB')
    await banner(w).get('button').trigger('click')
    expect(banner(w).exists()).toBe(false)
  })

  it('shows a refusal without a usage line when no limit applies', async () => {
    vi.mocked(getUploadUsage).mockResolvedValue(usage({ used_bytes: GB }))
    vi.mocked(uploadMedia).mockRejectedValueOnce(new Error("Could not upload clip.mp4: the site's upload limit is reached."))
    const w = await render()
    await choose(w)
    expect(row(w).isVisible()).toBe(true)
    expect(row(w).find('[role="progressbar"]').exists()).toBe(false)
    expect(banner(w).text()).toContain("Could not upload clip.mp4: the site's upload limit is reached.")
  })

  it('selects a file stored before a later request failed and shows the error', async () => {
    const { uploadMedia: send } = await vi.importActual<typeof import('@/api/media')>('@/api/media')
    vi.mocked(uploadMedia).mockImplementationOnce(send)
    refuseSecondUpload([entry('blog/first.png')], REFUSAL, 413)
    const w = await render()
    await choose(w, filesForTwoRequests())
    expect(w.emitted('select')).toEqual([['/media/blog/first.png', { alt: '', caption: '' }]])
    expect(banner(w).text()).toBe(`1 of 3 files uploaded. ${REFUSAL} Dismiss`)
    expect(w.emitted('media-changed')).toHaveLength(1)
  })

  it('falls back to a plain message when the error has none', async () => {
    vi.mocked(uploadMedia).mockRejectedValueOnce(new Error(''))
    const w = await render()
    await choose(w)
    expect(banner(w).text()).toContain('Could not upload the file.')
  })

  it('clears the banner when the next upload starts', async () => {
    vi.mocked(uploadMedia).mockRejectedValueOnce(new Error(REFUSAL)).mockImplementationOnce(() => new Promise(() => {}))
    const w = await render()
    await choose(w)
    expect(banner(w).exists()).toBe(true)
    await choose(w)
    expect(banner(w).exists()).toBe(false)
  })

  it.each([
    [{ space: 'vault' }, 'vault'],
    [{ uploadSpace: 'vault' }, 'vault'],
    [{ space: '' }, undefined],
    [{}, undefined],
  ])('stores an upload in the given space (%o)', async (space, target) => {
    vi.mocked(uploadMedia).mockResolvedValueOnce([])
    const w = await render(space)
    await choose(w)
    expect(uploadMedia).toHaveBeenCalledExactlyOnceWith(expect.anything(), target)
  })

  it('reloads the list and the usage after a stored upload too', async () => {
    vi.mocked(uploadMedia).mockResolvedValueOnce([entry('blog/clip.mp4')])
    const w = await render()
    await choose(w)
    expect(w.emitted('media-changed')).toHaveLength(1)
    expect(w.emitted('select')).toEqual([['/media/blog/clip.mp4', { alt: '', caption: '' }]])
    expect(getUploadUsage).toHaveBeenCalledTimes(2)
    expect(banner(w).exists()).toBe(false)
  })
})

describe('MediaBrowser select', () => {
  beforeEach(() => {
    vi.mocked(getUploadUsage).mockReset().mockResolvedValue(usage({ used_bytes: GB }))
    vi.mocked(getMediaMetadata).mockReset()
  })
  const pick = async (w: VueWrapper) => {
    // The click lands on the picture and bubbles to its tile.
    await w.get('img[alt="blog/cat.png"]').trigger('click')
    await flushPromises()
  }

  it('select_carries_library_alt_and_caption', async () => {
    vi.mocked(getMediaMetadata).mockResolvedValue({ alt_text: 'A grey cat asleep', caption: 'Mochi, 2025', can_edit: true })
    const w = await render()
    await pick(w)
    expect(getMediaMetadata).toHaveBeenCalledWith('blog/cat.png')
    expect(w.emitted('select')).toEqual([['/media/blog/cat.png', { alt: 'A grey cat asleep', caption: 'Mochi, 2025' }]])
  })

  it('sends the address to store and shows the signed one for a private file on S3', async () => {
    vi.mocked(getMediaMetadata).mockResolvedValue({ can_edit: true })
    const signed = 'https://s3.example/bucket/vault/secret.png?X-Amz-Expires=3600&X-Amz-Signature=abc'
    const w = await render()
    await w.setProps({ space: 'vault', mediaItems: [{ ...entry('vault/secret.png'), url: signed }] })
    const picture = w.get('img[alt="vault/secret.png"]')
    expect(picture.attributes('src')).toBe(signed)
    await picture.trigger('click')
    await flushPromises()
    expect(w.emitted('select')).toEqual([['/media/vault/secret.png', { alt: '', caption: '' }]])
  })

  it('sends the addresses to store in the order of selection', async () => {
    const files = ['one', 'two'].map(name => ({ ...entry(`blog/${name}.png`), url: `https://s3.example/${name}.png?X-Amz-Signature=abc` }))
    const w = await render()
    await w.setProps({ mediaItems: files, multiSelect: true })
    await w.get('img[alt="blog/two.png"]').trigger('click')
    await w.get('img[alt="blog/one.png"]').trigger('click')
    await w.findAll('button').at(-1)!.trigger('click')
    expect(w.emitted('multi-select')).toEqual([[['/media/blog/two.png', '/media/blog/one.png'], undefined]])
  })

  it.each(['blog/cat.png', '/media/blog/cat.png'])('lists a file on S3 under the post that names it as %s', async source => {
    const w = await render()
    await w.setProps({ body: `#media("${source}")`, mediaItems: [{ ...entry('blog/cat.png'), url: 'https://s3.example/cat.png?X-Amz-Signature=abc' }] })
    await w.get('img[alt="blog/cat.png"]').trigger('click')
    await flushPromises()
    expect(w.emitted('find')).toHaveLength(1)
    expect(w.emitted('select')).toBeUndefined()
  })

  it('select_without_metadata_sends_null', async () => {
    vi.mocked(getMediaMetadata).mockRejectedValue(new Error('offline'))
    const w = await render()
    await pick(w)
    expect(w.emitted('select')).toEqual([['/media/blog/cat.png', null]])
  })

  it('double_click_inserts_once', async () => {
    let finish!: (value: { alt_text: string; can_edit: boolean }) => void
    vi.mocked(getMediaMetadata).mockReturnValue(new Promise(resolve => { finish = resolve }))
    const w = await render()
    const picture = w.get('img[alt="blog/cat.png"]')
    await picture.trigger('click')
    await picture.trigger('click')
    expect(getMediaMetadata).toHaveBeenCalledTimes(1)
    finish({ alt_text: 'A grey cat asleep', can_edit: true })
    await flushPromises()
    expect(w.emitted('select')).toEqual([['/media/blog/cat.png', { alt: 'A grey cat asleep', caption: '' }]])
    // Once the read is done, the next click selects again.
    vi.mocked(getMediaMetadata).mockResolvedValue({ alt_text: 'A grey cat asleep', can_edit: true })
    await pick(w)
    expect(w.emitted('select')).toHaveLength(2)
  })

  it('closing_during_the_read_inserts_nothing', async () => {
    let finish!: (value: { alt_text: string; can_edit: boolean }) => void
    vi.mocked(getMediaMetadata).mockReturnValue(new Promise(resolve => { finish = resolve }))
    const w = await render()
    await w.get('img[alt="blog/cat.png"]').trigger('click')
    mounted.splice(mounted.indexOf(w), 1)
    w.unmount()
    finish({ alt_text: 'A grey cat asleep', can_edit: true })
    await flushPromises()
    expect(w.emitted('select')).toBeUndefined()
  })
})
