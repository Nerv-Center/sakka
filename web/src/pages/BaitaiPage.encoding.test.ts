import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { config, flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import { createMemoryHistory, createRouter } from 'vue-router'
import { nextTick, ref } from 'vue'
import en from '@/i18n/locales/en.json'
import BaitaiPage from './BaitaiPage.vue'
import { formatDateTime } from '@/utils/time-format'

beforeEach(() => { vi.spyOn(console, 'warn') })
afterEach(() => {
  try { expect(console.warn).not.toHaveBeenCalled() }
  finally { vi.restoreAllMocks() }
})

vi.stubGlobal('localStorage', {
  getItem: vi.fn().mockReturnValue(null),
  setItem: vi.fn(),
  removeItem: vi.fn(),
  clear: vi.fn(),
})

vi.stubGlobal('matchMedia', vi.fn(() => ({ matches: false, addEventListener: vi.fn(), removeEventListener: vi.fn() })))

const jobs = [
  { id: 1, media_filename: 'target.mp4', space: null, backend: 'local', kind: 'video', status: 'done', progress: 100, attempts: 1, last_error: null, created_at: 1, completed_at: 2, claimed_at: 1, params: { crf: 23, _encoding: { preset: { name: 'Web video' } } }, outputs: [{ format: 'mp4', path: '.variants/x.mp4', url: '/api/admin/baitai/jobs/1/output/mp4' }] },
  { id: 2, media_filename: 'other.mp4', space: null, backend: 'local', kind: 'video', status: 'pending', progress: 0, attempts: 0, last_error: null, created_at: 1, completed_at: null, claimed_at: null, params: null, outputs: [] },
]

const queue = { jobs: ref(jobs), encoderOnline: ref(false), loading: ref(false), error: ref(''), stale: ref(false), connected: ref(true), refreshing: ref(false), lastSyncedAt: ref(Date.now()), elapsedByJobId: ref(new Map()), refresh: vi.fn(), initialLoad: vi.fn() }
vi.mock('@/composables/useBaitaiQueue', () => ({ useBaitaiQueue: () => queue }))
const wrappers: ReturnType<typeof mount>[] = []
beforeEach(() => { queue.jobs.value = jobs.map(j => ({ ...j })); queue.error.value = ''; queue.lastSyncedAt.value = Date.now(); queue.connected.value = true })
afterEach(() => { wrappers.splice(0).forEach(w => w.unmount()) })
vi.mock('@/api/client', () => ({
  retryBaitaiJob: vi.fn(), cancelBaitaiJob: vi.fn(),
  getEncodingCatalog: vi.fn().mockResolvedValue({ presets: [], templates: [], defaults: {}, limits: { image_quality_min: 1, image_quality_max: 100, video_crf_min: 0, video_crf_max: 51, video_max_height: 8192, blender_max_frame: 10000, batch_max_files: 25 }, input_extensions: {} }),
  createEncodingPreset: vi.fn(), updateEncodingPreset: vi.fn(), deleteEncodingPreset: vi.fn(),
}))

async function render(query = '') {
  const router = createRouter({ history: createMemoryHistory(), routes: [
    { path: '/admin/baitai', component: BaitaiPage },
    { path: '/admin/media', component: { template: '<div />' } },
  ] })
  await router.push(`/admin/baitai${query}`)
  await router.isReady()
  config.global.plugins = [createI18n({ legacy: false, locale: 'en', messages: { en } }), router]
  config.global.stubs = { teleport: true }
  const wrapper = mount(BaitaiPage)
  wrappers.push(wrapper)
  await flushPromises()
  return { wrapper, router }
}

describe('Encoding jobs and presets page', () => {
  it('opens the URL-addressable presets tab', async () => {
    const { wrapper } = await render('?tab=presets')
    expect(wrapper.text()).toContain('Encoding presets')
    expect(wrapper.text()).toContain('No saved presets')
    expect(wrapper.find('table').exists()).toBe(false)
  })

  it('shows no explanation text when no encoder is online', async () => {
    const { wrapper } = await render('?media=target.mp4')
    expect(wrapper.text()).not.toContain('Jobs can still be queued')
  })

  it('shows the date and time a job was created in the table', async () => {
    const { wrapper } = await render('?media=target.mp4')
    expect(wrapper.get('tbody tr td.whitespace-nowrap').text()).toBe(formatDateTime(1, 'en'))
  })

  it('filters recent jobs by the Media filename query', async () => {
    const { wrapper } = await render('?media=target.mp4')
    expect(wrapper.text()).toContain('target.mp4')
    expect(wrapper.text()).not.toContain('other.mp4')
  })

  it('shows manual encoding metadata and admin output URLs without exposing raw metadata', async () => {
    const { wrapper } = await render('?media=target.mp4')
    await wrapper.get('tbody tr').trigger('click')
    expect(wrapper.text()).toContain('Web video')
    expect(wrapper.text()).not.toContain('_encoding')
    expect(wrapper.get('[data-testid="encoding-output-mp4"]').attributes('href')).toBe('/api/admin/baitai/jobs/1/output/mp4')
  })
})

describe('Encoding status and context', () => {
  it('does not call a browser connection a live encoder', async () => {
    const { wrapper } = await render()
    expect(wrapper.text()).toContain('Encoder offline')
    expect(wrapper.text()).not.toContain('live ·')
    expect(wrapper.text()).not.toContain('0s ago')
    expect(wrapper.find('[aria-label="Detail panel position"]').exists()).toBe(false)
  })
  it('offers Media instead of an empty table and meaningless filters for a new queue', async () => {
    queue.jobs.value = []
    const { wrapper } = await render()
    expect(wrapper.text()).toContain('No encoding jobs yet')
    expect(wrapper.find('a[href="/admin/media"]').text()).toBe('Open media')
    expect(wrapper.find('table').exists()).toBe(false)
    expect(wrapper.find('[aria-label="Filter by status"]').exists()).toBe(false)
  })
  it('keeps a selected job current after the queue snapshot is replaced', async () => {
    const { wrapper } = await render()
    await wrapper.get('tbody tr:nth-child(2)').trigger('click')
    expect(wrapper.text()).toContain('Cancel job')
    queue.jobs.value = jobs.map(j => j.id === 2 ? { ...j, status: 'done', progress: 100 } : j)
    await nextTick()
    expect(wrapper.text()).not.toContain('Cancel job')
    expect(wrapper.text()).toContain('completed successfully')
  })
  it('retains the last queue on refresh failure without claiming a fresh encoder status', async () => {
    const { wrapper } = await render()
    queue.error.value = 'Connection lost'
    await nextTick()
    expect(wrapper.text()).toContain('target.mp4')
    expect(wrapper.text()).toContain('Status unavailable')
  })
  it('hides queue connection controls on Presets', async () => {
    const { wrapper } = await render('?tab=presets')
    expect(wrapper.text()).not.toContain('Encoder offline')
    expect(wrapper.find('button[title="Refresh"]').exists()).toBe(false)
  })
})
