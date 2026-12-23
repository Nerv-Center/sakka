import { mount } from '@vue/test-utils'
import { ref } from 'vue'
import { createI18n } from 'vue-i18n'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import en from '@/i18n/locales/en.json'
import SearchSelect from '@/components/ui/SearchSelect.vue'
import Badge from '@/components/ui/Badge.vue'
import { formatDateTime } from '@/utils/time-format'
import PublishingBlock from './PublishingBlock.vue'

const state = vi.hoisted(() => ({ value: {} as Record<string, unknown> }))
vi.mock('@/composables/useEditorState', () => ({ useEditorState: () => state.value }))

const i18n = createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })

function mountWith(visibility: string) {
  state.value = {
    date: ref('2026-10-09'), byline: ref(''), versionNote: ref(''), isEditing: ref(true),
    publishAt: ref(null), visibility: ref(visibility), sticky: ref(false), postStatus: ref('published'), scheduleBlocked: ref(false),
  }
  return mount(PublishingBlock, { props: { zone: 'panel' }, global: { plugins: [i18n] } })
}

describe('visibility', () => {
  beforeEach(() => {
    state.value = {}
  })

  it('shows Private for a private post', () => {
    const wrapper = mountWith('private')
    expect(wrapper.get('button[aria-haspopup="listbox"]').text()).toBe('Private')
    wrapper.unmount()
  })

  it('offers Public, Unlisted and Private, and stores the choice', async () => {
    const wrapper = mountWith('public')
    await wrapper.get('button[aria-haspopup="listbox"]').trigger('click')
    const options = wrapper.findAll('[role="option"]')
    expect(options.map(option => option.text())).toEqual(['Public', 'Unlisted', 'Private'])
    await options[2]!.trigger('click')
    expect((state.value.visibility as { value: string }).value).toBe('private')
    expect(wrapper.get('button[aria-haspopup="listbox"]').text()).toBe('Private')
    wrapper.unmount()
  })

  it('cannot be cleared, so every change is public, unlisted or private', async () => {
    const wrapper = mountWith('private')
    expect(wrapper.find('button[aria-label="Clear"]').exists()).toBe(false)
    expect(wrapper.getComponent(SearchSelect).props('clearable')).toBe(false)
    const chosen: string[] = []
    for (const index of [0, 1, 2]) {
      await wrapper.get('button[aria-haspopup="listbox"]').trigger('click')
      await wrapper.findAll('[role="option"]')[index]!.trigger('click')
      chosen.push((state.value.visibility as { value: string }).value)
    }
    expect(chosen).toEqual(['public', 'unlisted', 'private'])
    wrapper.unmount()
  })
})

it.each(['header', 'panel'] as const)('shows Schedule blocked with the time instead of the status in the %s', zone => {
  const publishAt = '2099-12-26T09:00:00Z'
  state.value = {
    date: ref('2026-10-09'), byline: ref(''), versionNote: ref(''), isEditing: ref(true),
    publishAt: ref(publishAt), blockedTime: ref(publishAt), visibility: ref('public'), sticky: ref(false), postStatus: ref('scheduled'), scheduleBlocked: ref(true),
  }
  const wrapper = mount(PublishingBlock, { props: { zone }, global: { plugins: [i18n] } })
  const badge = wrapper.getComponent(Badge)
  expect([badge.props('variant'), badge.text(), badge.attributes('title')])
    .toEqual(['warning', `Schedule blocked: ${formatDateTime(publishAt, 'en')}`, undefined])
  expect(wrapper.find('.i-carbon-time').exists()).toBe(false)
  wrapper.unmount()
})
