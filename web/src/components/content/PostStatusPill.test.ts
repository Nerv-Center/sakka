import { afterEach, expect, it } from 'vitest'
import { flushPromises, mount, type VueWrapper } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import type { PostStatus } from '../../api/generated'
import { formatDateTime } from '../../utils/time-format'
import PostStatusPill from './PostStatusPill.vue'

const wrappers: VueWrapper[] = []
afterEach(() => { wrappers.splice(0).forEach(wrapper => wrapper.unmount()); document.body.innerHTML = '' })
const publishedAt = 1_794_492_120
function status(overrides: Partial<PostStatus> = {}): PostStatus {
  return { state: 'published', draftDiffers: false, liveChanged: false, scheduledFor: null, draftSavedAt: Math.floor(Date.now() / 1000) - 120,
    live: { version: 3, publishedAt, publishedBy: { id: 7, name: 'Mara Lindqvist' } }, ...overrides }
}
function mountPill(value: PostStatus, interactive = false) {
  const wrapper = mount(PostStatusPill, { props: { status: value, interactive }, attachTo: document.body,
    global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })] } })
  wrappers.push(wrapper)
  return wrapper
}
async function openPopover(wrapper: VueWrapper) {
  await wrapper.get('button').trigger('click'); await flushPromises()
  return document.querySelector<HTMLElement>('[role="dialog"]')!
}
const rows = (popover: HTMLElement) => [...popover.querySelectorAll('dl > div')].map(row => [row.querySelector('dt')!.textContent, row.querySelector('dd')!.textContent])
const named = (root: HTMLElement, name: string) => [...root.querySelectorAll('button')].find(button => button.textContent?.trim() === name)

it('shows one Published pill when the draft matches', async () => {
  const wrapper = mountPill(status(), true)
  expect(wrapper.get('.status-pill').text()).toBe('Published')
  expect(wrapper.find('.status-pill .changes').exists()).toBe(false)
  const popover = await openPopover(wrapper)
  expect(rows(popover)).toEqual([['Live:', `published ${formatDateTime(publishedAt)} by Mara Lindqvist`], ['Draft:', 'saved 2 minutes ago']])
  expect(popover.querySelectorAll('button')).toHaveLength(0)
})

it('adds the Changes not published segment while the draft differs', async () => {
  const wrapper = mountPill(status({ draftDiffers: true }), true)
  expect(wrapper.get('.status-pill').text()).toBe('Published Changes not published')
  expect(wrapper.get('.status-pill .changes').text()).toBe('Changes not published')
  const trigger = wrapper.get('button')
  expect(trigger.attributes('aria-haspopup')).toBe('dialog')
  expect(trigger.attributes('title')).toBe('Publication status')
  const popover = await openPopover(wrapper)
  expect(popover.getAttribute('aria-label')).toBe('Publication status')
  expect([...popover.querySelectorAll('button')].map(button => button.textContent?.trim())).toEqual(['View changes', 'Discard changes', 'Publish changes'])
  named(popover, 'View changes')!.click(); await flushPromises()
  expect(wrapper.emitted('view')).toHaveLength(1)
  named(await openPopover(wrapper), 'Discard changes')!.click(); await flushPromises()
  expect(wrapper.emitted('discard')).toHaveLength(1)
  named(await openPopover(wrapper), 'Publish changes')!.click(); await flushPromises()
  expect(wrapper.emitted('publish')).toHaveLength(1)
  // Each action closes the popover.
  expect(document.querySelector('[role="dialog"]')).toBeNull()
})

it('shows Draft and Scheduled badges', () => {
  const draft = mountPill(status({ state: 'draft', live: null }), true)
  expect(draft.text()).toBe('Draft')
  expect(draft.find('button').exists()).toBe(false)
  const scheduledFor = '2026-11-14T09:00:00Z'
  const scheduled = mountPill(status({ state: 'scheduled', live: null, scheduledFor }), true)
  expect(scheduled.text()).toBe('Scheduled: ' + formatDateTime(scheduledFor))
  expect(scheduled.find('button').exists()).toBe(false)
})

it('leaves out "by" when nobody is recorded as publisher', async () => {
  const wrapper = mountPill(status({ live: { version: 3, publishedAt, publishedBy: null } }), true)
  const popover = await openPopover(wrapper)
  expect(rows(popover)[0]).toEqual(['Live:', `published ${formatDateTime(publishedAt)}`])
})

it('is a plain pill without a popover unless interactive', () => {
  const wrapper = mountPill(status({ draftDiffers: true }))
  expect(wrapper.find('button').exists()).toBe(false)
  expect(wrapper.get('.status-pill').text()).toBe('Published Changes not published')
})
