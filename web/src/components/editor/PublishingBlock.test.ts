import { mount } from '@vue/test-utils'
import { ref } from 'vue'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import PublishingBlock from './PublishingBlock.vue'
import Badge from '@/components/ui/Badge.vue'

const state = vi.hoisted(() => ({ value: {} as Record<string, unknown> }))
vi.mock('@/composables/useEditorState', () => ({ useEditorState: () => state.value }))
vi.mock('vue-i18n', () => ({ useI18n: () => ({ t: (key: string) => key }) }))
vi.mock('@/composables/useLocale', () => ({ useLocale: () => ({ t: (key: string) => key, formatDate: (value: string) => value, locale: ref('en-GB') }) }))

describe('publication time', () => {
  beforeEach(() => {
    state.value = { date: ref('2026-10-09T07:00:53+09:00'), byline: ref('ZUN'), versionNote: ref(''), isEditing: ref(true), publishAt: ref(null), visibility: ref('public'), sticky: ref(false), postStatus: ref('published'), scheduleBlocked: ref(false) }
  })
  it('displays imported seconds without rewriting the stored timestamp', () => {
    const wrapper = mount(PublishingBlock, { props: { zone: 'panel' } })
    const time = wrapper.get('input[type="time"]').element as HTMLInputElement
    const local = new Date('2026-10-09T07:00:53+09:00')
    expect(time.value).toBe([local.getHours(), local.getMinutes(), local.getSeconds()].map(v => String(v).padStart(2, '0')).join(':'))
    expect((state.value.date as { value: string }).value).toBe('2026-10-09T07:00:53+09:00')
    wrapper.unmount()
  })
  it('can clear the optional time without changing scheduling', async () => {
    const wrapper = mount(PublishingBlock, { props: { zone: 'panel' } })
    const day = (wrapper.get('input[type="date"]').element as HTMLInputElement).value
    await wrapper.get('input[type="time"]').setValue('')
    expect((state.value.date as { value: string }).value).toBe(day)
    expect((state.value.publishAt as { value: unknown }).value).toBeNull()
    wrapper.unmount()
  })
  it('keeps the parts of a schedule time while its year is typed', async () => {
    const wrapper = mount(PublishingBlock, { props: { zone: 'panel' } })
    const field = wrapper.get<HTMLInputElement>('input[type="datetime-local"]')
    for (const year of ['0002', '0020', '0202', '2028']) {
      await field.setValue(`${year}-01-01T09:30`)
      expect(field.element.value).toBe(`${year}-01-01T09:30`)
    }
    wrapper.unmount()
  })
  it('keeps an incomplete date in the form instead of silently retaining the old timestamp', async () => {
    const wrapper = mount(PublishingBlock, { props: { zone: 'panel' } })
    await wrapper.get('input[type="date"]').setValue('')
    expect((state.value.date as { value: string }).value).not.toBe('2026-10-09T07:00:53+09:00')
    expect(wrapper.find('[role="alert"]').exists()).toBe(true)
    wrapper.unmount()
  })
})

describe('status badge', () => {
  const badgeFor = (status: string, zone: 'header' | 'panel') => {
    // The panel's date field needs a date; the header shows none without one.
    state.value = { date: ref(zone === 'panel' ? '2026-10-09T07:00:53+09:00' : null), byline: ref(''), versionNote: ref(''), isEditing: ref(false), publishAt: ref(null), visibility: ref('public'), sticky: ref(false), postStatus: ref(status), scheduleBlocked: ref(false) }
    const wrapper = mount(PublishingBlock, { props: { zone } })
    const badge = wrapper.getComponent(Badge)
    return { wrapper, variant: badge.props('variant'), dot: badge.props('dot'), text: badge.text() }
  }
  it.each([
    ['scheduled', 'scheduled', 'editor.publishingBlock.statusScheduled'],
    ['draft', 'draft', 'editor.publishingBlock.statusDraft'],
    ['published', 'published', 'editor.publishingBlock.statusPublished'],
    ['somethingNew', 'draft', 'editor.publishingBlock.statusDraft'],
  ])('draws %s as the %s badge with a dot', (status, variant, text) => {
    for (const zone of ['header', 'panel'] as const) {
      const result = badgeFor(status, zone)
      expect([result.variant, result.dot, result.text]).toEqual([variant, true, text])
      result.wrapper.unmount()
    }
  })
})
