import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { flushPromises, mount, type VueWrapper } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import { RouterLinkStub } from '@vue/test-utils'
import NumberStepper from '@/components/ui/NumberStepper.vue'
import en from '@/i18n/locales/en.json'

vi.mock('@/api/client', () => ({
  getCrawlerObservationStatus: vi.fn(),
  patchInstanceSettings: vi.fn(),
  patchUserSettings: vi.fn(),
  patchSpaceSettings: vi.fn(),
  triggerBuild: vi.fn(),
  lastRestartRequired: { value: [] },
}))

import { getCrawlerObservationStatus, patchInstanceSettings } from '@/api/client'
import CrawlerObservationSettings from './CrawlerObservationSettings.vue'

const status: Awaited<ReturnType<typeof getCrawlerObservationStatus>> = {
  observation: {
    config: { mode: 'observe', limits: { requests: 240, documents: 60, bytes: 20 * 1024 * 1024, concurrent: 8 } },
    window_seconds: 600,
    tracked_buckets: 7,
    queued_events: 1,
    dropped_events: 0,
    untracked_buckets: 0,
    observed_responses: 93,
  },
  providers: [
    { provider: 'google', availability: 'fresh', fresh: true, entry_count: 140, last_success_age_seconds: 60, last_failure_age_seconds: null },
    { provider: 'duck_duck_go', availability: 'missing', fresh: false, entry_count: 0, last_success_age_seconds: null, last_failure_age_seconds: 120 },
  ],
}

const initialValues = {
  'crawler.observation_mode': 'observe',
  'crawler.observation_requests': 240,
  'crawler.observation_documents': 60,
  'crawler.observation_mib': 20,
  'crawler.observation_concurrent': 8,
}

let wrapper: VueWrapper
const mountSettings = () => wrapper = mount(CrawlerObservationSettings, {
  props: { initialValues },
  global: {
    plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })],
    stubs: { RouterLink: RouterLinkStub },
  },
})

beforeEach(() => {
  vi.resetAllMocks()
  vi.mocked(getCrawlerObservationStatus).mockResolvedValue(status)
  vi.mocked(patchInstanceSettings).mockResolvedValue({ values: {}, restart_required: [] })
})

afterEach(() => wrapper?.unmount())

describe('crawler observation settings', () => {
  it('states that observation changes no access and exposes no enforcement control', async () => {
    mountSettings()
    await flushPromises()

    expect(wrapper.text()).toContain('No requests are blocked by observation')
    expect(wrapper.find('[data-setting-id="crawler.observation_mode"]').exists()).toBe(true)
    expect(wrapper.find('[data-setting-id="crawler.observation_enforcement"]').exists()).toBe(false)
    expect(wrapper.findAll('button').some(button => /enforce/i.test(button.text()))).toBe(false)
    expect(wrapper.findComponent(RouterLinkStub).props('to')).toEqual({
      path: '/admin/logs',
      query: { category: 'audit', search: 'crawler.observation' },
    })
    expect(wrapper.get('[data-testid="observation-status"]').text()).toContain('140 published ranges')
    expect(wrapper.get('[data-testid="observation-status"]').text()).not.toContain('140 addresses')
  })

  it('keeps the four bounded ten-minute thresholds in one disclosure', async () => {
    mountSettings()
    await flushPromises()

    expect(wrapper.find('[data-setting-id="crawler.observation_requests"]').exists()).toBe(false)
    await wrapper.get('[data-testid="observation-limits-toggle"] button').trigger('click')

    const expected = [
      ['requests', 1, 100_000],
      ['documents', 1, 500],
      ['mib', 1, 1_024],
      ['concurrent', 1, 128],
    ] as const
    for (const [key, min, max] of expected) {
      const row = wrapper.get(`[data-setting-id="crawler.observation_${key}"]`)
      expect(row.findComponent(NumberStepper).props()).toMatchObject({ min, max })
    }
    expect(wrapper.text()).toContain('10-minute window')
    expect(wrapper.text()).toContain('IP totals use 4×')
    expect(wrapper.text()).toContain('Distinct documents use the same threshold per client and account, and 4× for IP totals')
  })

  it('keeps a failed status load visible and retryable', async () => {
    vi.mocked(getCrawlerObservationStatus)
      .mockRejectedValueOnce(new Error('Observer unavailable'))
      .mockResolvedValueOnce(status)

    mountSettings()
    await flushPromises()
    expect(wrapper.get('[data-testid="observation-status-error"]').text()).toContain('Observer unavailable')

    await wrapper.get('[data-testid="observation-status-retry"]').trigger('click')
    await flushPromises()
    expect(wrapper.find('[data-testid="observation-status-error"]').exists()).toBe(false)
    expect(wrapper.get('[data-testid="observation-status"]').text()).toContain('93 responses observed')
    expect(getCrawlerObservationStatus).toHaveBeenCalledTimes(2)
  })

  it('keeps a successful setting save when the following status refresh fails', async () => {
    mountSettings()
    await flushPromises()
    await wrapper.get('[data-testid="observation-limits-toggle"] button').trigger('click')
    vi.mocked(getCrawlerObservationStatus).mockRejectedValueOnce(new Error('Refresh unavailable'))

    const requests = wrapper.get('[data-setting-id="crawler.observation_requests"]')
    await requests.get<HTMLInputElement>('[data-testid="stepper-value"]').setValue('321')
    await flushPromises()

    expect(patchInstanceSettings).toHaveBeenCalledWith({ 'crawler.observation_requests': 321 })
    expect(requests.attributes('data-state')).toBe('saved')
    expect(requests.get<HTMLInputElement>('[data-testid="stepper-value"]').element.value).toBe('321')
    expect(wrapper.get('[data-testid="observation-status-error"]').text()).toContain('Refresh unavailable')
  })
})
