import { afterEach, expect, it } from 'vitest'
import { enableAutoUnmount, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import type { PostEntry } from '@/api/types'
import QuickEditRow from './QuickEditRow.vue'
import LicensePicker from '@/components/ui/LicensePicker.vue'
import PublicationDateInput from '@/components/ui/PublicationDateInput.vue'
import SearchSelect from '@/components/ui/SearchSelect.vue'

enableAutoUnmount(afterEach)
const status = (state: 'published' | 'draft' | 'scheduled' | 'scheduleBlocked') => ({ state, scheduledFor: null, invalidPublishAt: null, draftDiffers: true, liveChanged: false, live: null, draftSavedAt: 0 })
const post = (fields: Partial<PostEntry>): PostEntry => ({ slug: 'story', title: 'Story', summary: null, space: 'example', category: 'general', date: '2026-01-01',
  modified: null, tags: [], draft: false, sticky: false, content_type: 'post', publish_at: null, visibility: 'public', parent_category: null, parent_slug: null,
  license: null, cover: null, last_editor: null, ...fields })
function render(entry: PostEntry) {
  return mount(QuickEditRow, { props: { post: entry, allTags: [], saving: false, colspan: 4, defaultLicense: 'CC BY 4.0' },
    global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })], stubs: { RouterLink: { template: '<a><slot /></a>' }, LicensePicker: true, SearchSelect: true, PublicationDateInput: true } } })
}
const draftSwitch = (wrapper: ReturnType<typeof render>) => wrapper.get('button[role="switch"][aria-label="Draft"]')

it('shows a published post with a saved change as not a draft, and turning Draft on sends it', async () => {
  const wrapper = render(post({ draft: true, status: status('published') }))
  expect(draftSwitch(wrapper).attributes('aria-checked')).toBe('false')
  await draftSwitch(wrapper).trigger('click')
  await wrapper.get('form').trigger('submit')
  expect(wrapper.emitted('save')).toEqual([[{ draft: true }]])
})

it('shows a post never published as a draft', () => {
  expect(draftSwitch(render(post({ draft: true, status: status('draft') }))).attributes('aria-checked')).toBe('true')
})

it('shows a draft with a blocked schedule as a draft', () => {
  expect(draftSwitch(render(post({ draft: true, status: status('scheduleBlocked') }))).attributes('aria-checked')).toBe('true')
})

it('offers only the title and the draft state of a post that is changed in part', async () => {
  const wrapper = render(post({ draft: true, status: status('scheduleBlocked'), limited_editing: true }))
  const enabled = () => wrapper.findAll<HTMLInputElement>('fieldset input, fieldset button').filter(control => !control.element.disabled).map(control => control.attributes('aria-label'))
  expect(enabled()).toEqual(['Title', 'Draft'])
  for (const part of [LicensePicker, SearchSelect, PublicationDateInput]) expect(wrapper.findComponent(part as typeof LicensePicker).props('disabled')).toBe(true)
  await wrapper.setProps({ post: post({ draft: true }) })
  expect(enabled()).toHaveLength(4)
  for (const part of [LicensePicker, SearchSelect, PublicationDateInput]) expect(wrapper.findComponent(part as typeof LicensePicker).props('disabled')).toBe(false)
})

it('names the effective license in the license field placeholder', () => {
  expect(render(post({})).findComponent(LicensePicker).props('placeholder')).toBe('Default (CC BY 4.0)')
})
