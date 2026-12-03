import { beforeEach, describe, expect, it, vi } from 'vitest'
import { config, flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import { getUploadUsage } from '@/api/media'
import type { UploadUsage } from '@/api/types'
import UploadUsageLine from './UploadUsageLine.vue'

vi.mock('@/api/media', () => ({ getUploadUsage: vi.fn() }))

config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]

const GB = 1024 ** 3

function usage(fields: Partial<UploadUsage>): UploadUsage {
  return {
    used_bytes: 0, allowance_bytes: null,
    site_used_bytes: null, site_cap_bytes: null, free_space_floor_bytes: null,
    ...fields,
  }
}

async function render(u: UploadUsage) {
  vi.mocked(getUploadUsage).mockResolvedValue(u)
  const w = mount(UploadUsageLine)
  await flushPromises()
  return w
}

describe('UploadUsageLine', () => {
  beforeEach(() => vi.clearAllMocks())

  it('shows the account usage against its allowance with a bar', async () => {
    const w = await render(usage({ used_bytes: 1.2 * GB, allowance_bytes: 2 * GB }))
    expect(w.text()).toBe('Your uploads: 1.2 GB of 2.0 GB')
    const bar = w.get('[role="progressbar"]')
    expect(bar.attributes('aria-valuenow')).toBe('60')
    expect(bar.attributes('aria-label')).toBe('Your uploads: 1.2 GB of 2.0 GB')
    expect(bar.find('.bg-admin-accent').exists()).toBe(true)
    expect(bar.find('.bg-admin-warning').exists()).toBe(false)
  })

  it('rounds the used figure down and the limit as usual', async () => {
    const w = await render(usage({ used_bytes: 2093796557, allowance_bytes: 2 * GB }))
    expect(w.text()).toBe('Your uploads: 1.9 GB of 2.0 GB')
  })

  it('shows the site usage against the cap for an admin', async () => {
    const w = await render(usage({ used_bytes: 3 * GB, site_used_bytes: 18.4 * GB, site_cap_bytes: 50 * GB }))
    expect(w.text()).toBe('Site uploads: 18.4 GB of 50.0 GB')
    expect(w.get('[role="progressbar"]').attributes('aria-valuenow')).toBe('37')
  })

  it('renders nothing when neither an allowance nor a site cap applies', async () => {
    const w = await render(usage({ used_bytes: 3 * GB, site_used_bytes: 18.4 * GB }))
    expect(w.text()).toBe('')
    expect(w.find('[role="progressbar"]').exists()).toBe(false)
  })

  it('renders nothing when the usage cannot be loaded', async () => {
    vi.mocked(getUploadUsage).mockRejectedValue(new Error('offline'))
    const w = mount(UploadUsageLine)
    await flushPromises()
    expect(w.text()).toBe('')
  })

  it('uses the warning colour from 95 percent', async () => {
    const below = await render(usage({ used_bytes: 0.94 * 2 * GB, allowance_bytes: 2 * GB }))
    expect(below.get('[role="progressbar"]').find('.bg-admin-warning').exists()).toBe(false)
    const at = await render(usage({ used_bytes: 0.95 * 2 * GB, allowance_bytes: 2 * GB }))
    expect(at.get('[role="progressbar"]').find('.bg-admin-warning').exists()).toBe(true)
  })

  it('caps the bar at 100 percent when usage is over the limit', async () => {
    const w = await render(usage({ used_bytes: 3 * GB, allowance_bytes: 2 * GB }))
    expect(w.get('[role="progressbar"]').attributes('aria-valuenow')).toBe('100')
  })

  it('loads the usage again on reload', async () => {
    const w = await render(usage({ used_bytes: 1.2 * GB, allowance_bytes: 2 * GB }))
    vi.mocked(getUploadUsage).mockResolvedValue(usage({ used_bytes: 1.9 * GB, allowance_bytes: 2 * GB }))
    await (w.vm as unknown as { reload: () => Promise<void> }).reload()
    await flushPromises()
    expect(getUploadUsage).toHaveBeenCalledTimes(2)
    expect(w.text()).toBe('Your uploads: 1.9 GB of 2.0 GB')
  })

  it('ignores a reload that finishes after a newer one', async () => {
    const w = await render(usage({ used_bytes: 1.2 * GB, allowance_bytes: 2 * GB }))
    let finishOld!: (u: UploadUsage) => void
    vi.mocked(getUploadUsage)
      .mockReturnValueOnce(new Promise(r => { finishOld = r }))
      .mockResolvedValueOnce(usage({ used_bytes: 1.9 * GB, allowance_bytes: 2 * GB }))
    const reload = (w.vm as unknown as { reload: () => Promise<void> }).reload
    const older = reload()
    await reload()
    finishOld(usage({ used_bytes: 1.5 * GB, allowance_bytes: 2 * GB }))
    await older
    await flushPromises()
    expect(w.text()).toBe('Your uploads: 1.9 GB of 2.0 GB')
  })

  it('keeps the last figure when a reload fails', async () => {
    const w = await render(usage({ used_bytes: 1.2 * GB, allowance_bytes: 2 * GB }))
    vi.mocked(getUploadUsage).mockRejectedValue(new Error('offline'))
    await (w.vm as unknown as { reload: () => Promise<void> }).reload()
    await flushPromises()
    expect(w.text()).toBe('Your uploads: 1.2 GB of 2.0 GB')
  })

  it('reports whether it shows a line', async () => {
    const w = await render(usage({ used_bytes: 1.2 * GB, allowance_bytes: 2 * GB }))
    expect(w.emitted('shown')).toEqual([[true]])
    vi.mocked(getUploadUsage).mockResolvedValue(usage({ used_bytes: 1.2 * GB }))
    await (w.vm as unknown as { reload: () => Promise<void> }).reload()
    await flushPromises()
    expect(w.emitted('shown')).toEqual([[true], [false]])
  })

  it('keeps the media page spacing unless told to drop it', async () => {
    const page = await render(usage({ used_bytes: GB, allowance_bytes: 2 * GB }))
    expect(page.classes()).toContain('mb-3.5')
    vi.mocked(getUploadUsage).mockResolvedValue(usage({ used_bytes: GB, allowance_bytes: 2 * GB }))
    const row = mount(UploadUsageLine, { props: { flush: true } })
    await flushPromises()
    expect(row.classes()).not.toContain('mb-3.5')
    expect(row.classes()).toContain('max-w-[360px]')
  })
})
