import { mount } from '@vue/test-utils'
import { ref } from 'vue'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import PublishingBlock from './PublishingBlock.vue'

const state = vi.hoisted(() => ({ value: {} as Record<string, unknown> }))
vi.mock('@/composables/useEditorState', () => ({ useEditorState: () => state.value }))
vi.mock('vue-i18n', () => ({ useI18n: () => ({ t: (key: string) => key }) }))
vi.mock('@/composables/useLocale', () => ({ useLocale: () => ({ t: (key: string) => key, formatDate: (value: string) => value, locale: ref('en-GB') }) }))

describe('publication time', () => {
  beforeEach(() => {
    state.value = { date: ref('2026-10-09T07:00:53+09:00'), byline: ref('ZUN'), versionNote: ref(''), isEditing: ref(true), publishAt: ref(null), visibility: ref('public'), sticky: ref(false), postStatus: ref('published') }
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
  it('keeps an incomplete date in the form instead of silently retaining the old timestamp', async () => {
    const wrapper = mount(PublishingBlock, { props: { zone: 'panel' } })
    await wrapper.get('input[type="date"]').setValue('')
    expect((state.value.date as { value: string }).value).not.toBe('2026-10-09T07:00:53+09:00')
    expect(wrapper.find('[role="alert"]').exists()).toBe(true)
    wrapper.unmount()
  })
})
