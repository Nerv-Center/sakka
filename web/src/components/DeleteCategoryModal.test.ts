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
    props: { category: { slug: 'general', name: 'General', post_count: 2 } as never, spaces: [], currentSpace: 'example',
      posts: [post('live', { draft: true, status: status('published') }), post('unpublished', { draft: true, status: status('draft') })] as never },
    global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })], stubs: { BaseModal: { template: '<div><slot /><slot name="footer" /></div>' }, SearchSelect: true } } })
  await flushPromises()
  const rows = wrapper.findAll('label').filter(row => row.text().includes('2026-01-01'))
  expect(rows.map(row => [row.text().split('2026')[0]!.trim(), row.text().includes('Draft')])).toEqual([['live', false], ['unpublished', true]])
})

it('draws the draft chip as the draft Badge the posts table uses', async () => {
  const wrapper = mount(DeleteCategoryModal, {
    props: { category: { slug: 'general', name: 'General', post_count: 1 } as never, spaces: [], currentSpace: 'example',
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
    props: { category: { slug: 'reviews', name: 'Reviews', post_count: 1 } as never, spaces: [], currentSpace: 'example',
      posts: [post('unpublished', { draft: true, status: status('draft') })] as never },
    global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })], stubs: { BaseModal: { template: '<div><slot /><slot name="footer" /></div>' }, SearchSelect: true } } })
  await flushPromises()
  await wrapper.findAll('input[type="checkbox"]')[1]!.trigger('change')
  const options = wrapper.findComponent({ name: 'SearchSelect' }).props('options') as { slug: string }[]
  expect(options.map(c => c.slug)).toEqual(['general'])
})

it('shows an error inside the dialog, and Dismiss asks to clear it', async () => {
  const wrapper = mount(DeleteCategoryModal, {
    props: { category: { slug: 'travel', name: 'Travel', post_count: 1 } as never, spaces: [], currentSpace: 'example',
      posts: [post('unpublished', { draft: true, status: status('draft') })] as never, error: 'Gateway Timeout' },
    global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })], stubs: { BaseModal: { template: '<div><slot /><slot name="footer" /></div>' }, SearchSelect: true } } })
  await flushPromises()
  expect(wrapper.text()).toContain('Gateway Timeout')
  expect(wrapper.get('[role="alert"]').text()).toContain('Gateway Timeout')
  await wrapper.get('.error-banner-dismiss').trigger('click')
  expect(wrapper.emitted('dismissError')).toHaveLength(1)
})
