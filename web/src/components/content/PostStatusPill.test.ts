import { afterEach, expect, it, vi } from 'vitest'
import { flushPromises, mount, type VueWrapper } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import type { PostStatus } from '../../api/generated'
import { formatDateTime, formatRelative } from '../../utils/time-format'
import PostStatusPill from './PostStatusPill.vue'
import Badge from '../ui/Badge.vue'
import { useLocale } from '../../composables/useLocale'

// happy-dom has no popover API; the fake toggles AnchoredPanel from its trigger.
vi.mock('mood-web/vue', async importOriginal => ({ ...await importOriginal<typeof import('mood-web/vue')>(), usePopover: (await import('../../../test/fake-use-popover')).fakeUsePopover() }))

const wrappers: VueWrapper[] = []
afterEach(() => { useLocale().setLocale(null); wrappers.splice(0).forEach(wrapper => wrapper.unmount()); document.body.innerHTML = '' })
const publishedAt = 1_794_492_120
function status(overrides: Partial<PostStatus> = {}): PostStatus {
  return { state: 'published', draftDiffers: false, liveChanged: false, scheduledFor: null, invalidPublishAt: null, draftSavedAt: Math.floor(Date.now() / 1000) - 120,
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

it('shows an invalid publish time as a warning badge with the stored value in its title', () => {
  const wrapper = mountPill(status({ state: 'invalidPublishAt', invalidPublishAt: '2099-06-01 09:00' }))
  const badge = wrapper.getComponent(Badge)
  expect([badge.props('variant'), badge.text(), badge.attributes('title')])
    .toEqual(['warning', 'Invalid publish time', 'Stored value: 2099-06-01 09:00'])
  expect(wrapper.find('.status-pill').exists()).toBe(false)
})

it.each([
  { scheduledFor: '2026-12-26T09:00:00Z', text: 'Schedule blocked: ' + formatDateTime('2026-12-26T09:00:00Z', 'en') },
  { scheduledFor: '2026-12-26T09:00:00.000000000Z', text: 'Schedule blocked: ' + formatDateTime('2026-12-26T09:00:00Z', 'en') },
  { scheduledFor: 'soon', text: 'Schedule blocked' },
  { scheduledFor: null, text: 'Schedule blocked' },
])('shows a blocked schedule for $scheduledFor as "$text" instead of Draft', ({ scheduledFor, text }) => {
  const wrapper = mountPill(status({ state: 'scheduleBlocked', live: null, scheduledFor }), true)
  const badges = wrapper.findAllComponents(Badge)
  expect(badges.map(badge => [badge.props('variant'), badge.text(), badge.attributes('title')])).toEqual([['warning', text, undefined]])
})

it('shows one Published pill when the draft matches', async () => {
  const wrapper = mountPill(status(), true)
  expect(wrapper.get('.status-pill').text()).toBe('Published')
  expect(wrapper.find('.status-pill .changes').exists()).toBe(false)
  const popover = await openPopover(wrapper)
  expect(rows(popover)).toEqual([['Live:', `published ${formatDateTime(publishedAt, 'en')} by Mara Lindqvist`], ['Draft:', 'saved 2 minutes ago']])
  expect(popover.querySelectorAll('button')).toHaveLength(0)
})

it('adds the Changes not published segment while the draft differs', async () => {
  const wrapper = mountPill(status({ draftDiffers: true }), true)
  expect(wrapper.get('.status-pill').text()).toBe('Published Changes not published')
  expect(wrapper.get('.status-pill .changes').text()).toBe('Changes not published')
  expect(badges(wrapper)).toEqual([['published', 'Published'], ['warning', 'Changes not published']])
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
  expect(document.querySelector('[role="dialog"][data-state="open"]')).toBeNull()
})

it('shows Draft and Scheduled badges', () => {
  const draft = mountPill(status({ state: 'draft', live: null }), true)
  expect(draft.text()).toBe('Draft')
  expect(draft.find('button').exists()).toBe(false)
  const scheduledFor = '2026-11-14T09:00:00Z'
  const scheduled = mountPill(status({ state: 'scheduled', live: null, scheduledFor }), true)
  expect(scheduled.text()).toBe('Scheduled: ' + formatDateTime(scheduledFor, 'en'))
  expect(scheduled.find('button').exists()).toBe(false)
})

it('leaves out "by" when nobody is recorded as publisher', async () => {
  const wrapper = mountPill(status({ live: { version: 3, publishedAt, publishedBy: null } }), true)
  const popover = await openPopover(wrapper)
  expect(rows(popover)[0]).toEqual(['Live:', `published ${formatDateTime(publishedAt, 'en')}`])
})

const badges = (wrapper: VueWrapper) => wrapper.findAllComponents(Badge).map(badge => [badge.props('variant'), badge.text()])

it('shows Published and Changes not published as two badges unless interactive', () => {
  const wrapper = mountPill(status({ draftDiffers: true }))
  expect(wrapper.find('button').exists()).toBe(false)
  expect(wrapper.find('.status-pill').exists()).toBe(false)
  expect(badges(wrapper)).toEqual([['published', 'Published'], ['warning', 'Changes not published']])
})

it('shows only the Published badge unless interactive when the draft matches', () => {
  expect(badges(mountPill(status()))).toEqual([['published', 'Published']])
})

it('formats dates in the site locale when one is set, and in the page language otherwise', async () => {
  const pageLanguage = await openPopover(mountPill(status(), true))
  expect(rows(pageLanguage)[0]![1]).toBe(`published ${formatDateTime(publishedAt, 'en')} by Mara Lindqvist`)
  wrappers.splice(0).forEach(wrapper => wrapper.unmount()); document.body.innerHTML = ''
  useLocale().setLocale('de-DE')
  const site = await openPopover(mountPill(status(), true))
  expect(rows(site)).toEqual([['Live:', `published ${formatDateTime(publishedAt, 'de-DE')} by Mara Lindqvist`], ['Draft:', `saved ${formatRelative(Math.floor(Date.now() / 1000) - 120, Date.now(), 'de-DE')}`]])
  expect(formatDateTime(publishedAt, 'de-DE')).not.toBe(formatDateTime(publishedAt, 'en'))
  const scheduledFor = '2026-11-14T09:00:00Z'
  expect(mountPill(status({ state: 'scheduled', live: null, scheduledFor })).text()).toBe('Scheduled: ' + formatDateTime(scheduledFor, 'de-DE'))
})

it('is not a popover trigger when there is nothing to show, as for a published file post', () => {
  // A published post not yet saved as a record: the engine knows no live version, save time or difference.
  const wrapper = mountPill(status({ live: null, draftSavedAt: null, draftDiffers: false }), true)
  expect(wrapper.find('button').exists()).toBe(false)
  expect(wrapper.get('.status-pill').text()).toBe('Published')
})

it('disables the popover actions while busy', async () => {
  const wrapper = mountPill(status({ draftDiffers: true }), true)
  await wrapper.setProps({ busy: true })
  const popover = await openPopover(wrapper)
  expect([...popover.querySelectorAll('button')].map(button => button.disabled)).toEqual([true, true, true])
  // The trigger itself still opens, so the author can read what is live.
  expect(rows(popover)).toHaveLength(2)
})

it('shows no pill for a state it does not know', () => {
  const wrapper = mountPill(status({ state: 'archived' as PostStatus['state'], live: null }))
  expect(wrapper.text()).toBe('')
  expect(wrapper.findComponent(Badge).exists()).toBe(false)
  expect(wrapper.find('.status-pill').exists()).toBe(false)
})
