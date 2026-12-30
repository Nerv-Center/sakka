import { afterEach, expect, it, vi } from 'vitest'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import type { PostEntry } from '@/api/types'
import DeleteCategoryModal from './DeleteCategoryModal.vue'

vi.mock('@/api/client', () => ({ listCategories: vi.fn(async () => []) }))
import { listCategories } from '@/api/client'
enableAutoUnmount(afterEach)
const status = (state: 'published' | 'draft') => ({ state, scheduledFor: null, invalidPublishAt: null, draftDiffers: true, liveChanged: false, live: null, draftSavedAt: 0 })
const post = (slug: string, fields: Partial<PostEntry>) => ({ slug, title: slug, summary: null, date: '2026-01-01', tags: [], draft: false, sticky: false,
  content_type: 'post', publish_at: null, visibility: 'public', parent_category: null, parent_slug: null, license: null, cover: null, ...fields })

it('badges only posts that are drafts, not a published post with a saved change', async () => {
  const wrapper = mount(DeleteCategoryModal, {
    props: { category: { slug: 'general', name: 'General', post_count: 2 } as never, spaces: [], currentSpace: 'example', count: { posts: 1, drafts: 1 },
      posts: [post('live', { draft: true, status: status('published') }), post('unpublished', { draft: true, status: status('draft') })] as never },
    global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })], stubs: { BaseModal: { template: '<div><slot /><slot name="footer" /></div>' }, SearchSelect: true } } })
  await flushPromises()
  const rows = wrapper.findAll('label').filter(row => row.text().includes('2026-01-01'))
  expect(rows.map(row => [row.text().split('2026')[0]!.trim(), row.text().includes('Draft')])).toEqual([['live', false], ['unpublished', true]])
})

it('draws the draft chip as the draft Badge the posts table uses', async () => {
  const wrapper = mount(DeleteCategoryModal, {
    props: { category: { slug: 'general', name: 'General', post_count: 1 } as never, spaces: [], currentSpace: 'example', count: { posts: 1, drafts: 1 },
      posts: [post('unpublished', { draft: true, status: status('draft') })] as never },
    global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })], stubs: { BaseModal: { template: '<div><slot /><slot name="footer" /></div>' }, SearchSelect: true } } })
  await flushPromises()
  const chip = wrapper.findAll('[class*="badge--"]').find(el => el.text() === 'Draft')
  expect(chip).toBeDefined()
  expect(chip!.classes()).toContain('badge--draft')
})

it('does not offer a category that is being deleted as a destination', async () => {
  vi.mocked(listCategories).mockResolvedValueOnce([
    { slug: 'travel', name: 'Travel', post_count: 4, deleting: true },
    { slug: 'general', name: 'General', post_count: 2 },
  ] as never)
  const wrapper = mount(DeleteCategoryModal, {
    props: { category: { slug: 'reviews', name: 'Reviews', post_count: 1 } as never, spaces: [], currentSpace: 'example', count: { posts: 1, drafts: 1 },
      posts: [post('unpublished', { draft: true, status: status('draft') })] as never },
    global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })], stubs: { BaseModal: { template: '<div><slot /><slot name="footer" /></div>' }, SearchSelect: true } } })
  await flushPromises()
  await wrapper.findAll('input[type="checkbox"]')[1]!.trigger('change')
  const options = wrapper.findComponent({ name: 'SearchSelect' }).props('options') as { slug: string }[]
  expect(options.map(c => c.slug)).toEqual(['general'])
})

it('shows an error inside the dialog, and Dismiss asks to clear it', async () => {
  const wrapper = mount(DeleteCategoryModal, {
    props: { category: { slug: 'travel', name: 'Travel', post_count: 1 } as never, spaces: [], currentSpace: 'example', count: { posts: 1, drafts: 1 },
      posts: [post('unpublished', { draft: true, status: status('draft') })] as never, error: 'Gateway Timeout' },
    global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })], stubs: { BaseModal: { template: '<div><slot /><slot name="footer" /></div>' }, SearchSelect: true } } })
  await flushPromises()
  expect(wrapper.text()).toContain('Gateway Timeout')
  expect(wrapper.get('[role="alert"]').text()).toContain('Gateway Timeout')
  await wrapper.get('.error-banner-dismiss').trigger('click')
  expect(wrapper.emitted('dismissError')).toHaveLength(1)
})

function mountWith(count: { posts: number; drafts: number }, posts: ReturnType<typeof post>[]) {
  return mount(DeleteCategoryModal, {
    props: { category: { slug: 'travel', name: 'Travel', post_count: count.posts } as never, spaces: [], currentSpace: 'example', count, posts: posts as never },
    global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })], stubs: { BaseModal: { template: '<div><slot /><slot name="footer" /></div>' }, SearchSelect: true } } })
}
const toGeneral = (wrapper: ReturnType<typeof mountWith>) => wrapper.find('[data-testid="delete-category-to-general"]')

it('counts the drafts of other writers that the list does not show', async () => {
  const wrapper = mountWith({ posts: 60, drafts: 220 }, [post('harbour', { status: status('published') }), post('notes', { draft: true, status: status('draft') })])
  await flushPromises()
  expect(toGeneral(wrapper).text()).toBe('60 posts and 220 drafts will be moved to General.')
  expect(wrapper.text()).not.toContain('redistributed')
  expect(wrapper.findAll('label').filter(row => row.text().includes('2026-01-01'))).toHaveLength(2)
})

it('leaves out a count that is 0', async () => {
  const posts = mountWith({ posts: 3, drafts: 0 }, [post('harbour', { status: status('published') })])
  const drafts = mountWith({ posts: 0, drafts: 1 }, [post('notes', { draft: true, status: status('draft') })])
  await flushPromises()
  expect(toGeneral(posts).text()).toBe('3 posts will be moved to General.')
  expect(toGeneral(drafts).text()).toBe('1 draft will be moved to General.')
})

it('takes the selected posts and drafts out of what moves to General', async () => {
  const wrapper = mountWith({ posts: 60, drafts: 220 }, [post('harbour', { status: status('published') }), post('notes', { draft: true, status: status('draft') })])
  await flushPromises()
  const boxes = wrapper.findAll('input[type="checkbox"]')
  await boxes[1]!.trigger('change')
  await boxes[2]!.trigger('change')
  expect(toGeneral(wrapper).text()).toBe('59 posts and 219 drafts will be moved to General.')
})

it('says nothing about General when every post goes to the selected category', async () => {
  const wrapper = mountWith({ posts: 1, drafts: 0 }, [post('harbour', { status: status('published') })])
  await flushPromises()
  await wrapper.findAll('input[type="checkbox"]')[1]!.trigger('change')
  expect(toGeneral(wrapper).exists()).toBe(false)
})

it('shows no list and no checkbox for a category with only drafts', async () => {
  const wrapper = mountWith({ posts: 0, drafts: 2 }, [])
  await flushPromises()
  expect(wrapper.find('input[type="checkbox"]').exists()).toBe(false)
  expect(wrapper.find('.border').exists()).toBe(false)
  expect(toGeneral(wrapper).text()).toBe('2 drafts will be moved to General.')
})
