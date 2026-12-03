import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { config, flushPromises, mount, type VueWrapper } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import { getUploadUsage, uploadMedia } from '@/api/media'
import type { MediaEntry, UploadUsage } from '@/api/types'
import MediaBrowser from './MediaBrowser.vue'

vi.mock('@/api/media', () => ({ getUploadUsage: vi.fn(), uploadMedia: vi.fn() }))

config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]

const GB = 1024 ** 3
const REFUSAL = 'Could not upload clip.mp4: your upload limit is reached, 1.9 GB of 2.0 GB used. This file is 48.2 MB.'
const usage = (fields: Partial<UploadUsage> = {}): UploadUsage => ({
  used_bytes: 0, allowance_bytes: null, site_used_bytes: null, site_cap_bytes: null, free_space_floor_bytes: null, ...fields,
})
const entry = (name: string): MediaEntry => ({ name, url: `/media/${name}`, size: 10, content_type: 'image/png' } as MediaEntry)

const mounted: VueWrapper[] = []
afterEach(() => { for (const w of mounted.splice(0)) w.unmount() })
async function render() {
  const w = mount(MediaBrowser, { props: { mediaItems: [entry('blog/cat.png')], loading: false, space: 'blog' }, attachTo: document.body })
  mounted.push(w)
  await flushPromises()
  return w
}
async function choose(w: VueWrapper) {
  const input = w.get('input[type="file"]')
  Object.defineProperty(input.element, 'files', { configurable: true, value: [new File(['x'], 'clip.mp4', { type: 'video/mp4' })] })
  await input.trigger('change')
  await flushPromises()
}
const row = (w: VueWrapper) => w.find('.upload-usage-row')
const banner = (w: VueWrapper) => w.find('.upload-banner')

describe('MediaBrowser upload usage and refusals', () => {
  beforeEach(() => {
    vi.mocked(getUploadUsage).mockReset().mockResolvedValue(usage({ used_bytes: 1.2 * GB, allowance_bytes: 2 * GB }))
    vi.mocked(uploadMedia).mockReset()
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

  it('reloads the list and the usage after a stored upload too', async () => {
    vi.mocked(uploadMedia).mockResolvedValueOnce([entry('blog/clip.mp4')])
    const w = await render()
    await choose(w)
    expect(w.emitted('media-changed')).toHaveLength(1)
    expect(w.emitted('select')).toEqual([['/media/blog/clip.mp4']])
    expect(getUploadUsage).toHaveBeenCalledTimes(2)
    expect(banner(w).exists()).toBe(false)
  })
})
