import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { mount, flushPromises } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import type { SpaceInfo } from '@/api/types'
import SpacePagesSurface from './SpacePagesSurface.vue'
import ListPagination from '@/components/ui/ListPagination.vue'

const api = vi.hoisted(() => ({ listSpacePages: vi.fn(), getSpacePageTemplates: vi.fn(), createSpacePage: vi.fn(), deleteSpacePage: vi.fn() }))
const push = vi.hoisted(() => vi.fn())
vi.mock('@/api/space-pages', () => api)
vi.mock('vue-router', () => ({ useRouter: () => ({ push }) }))
vi.mock('@/api/client', () => ({}))
const scope = { slug: 'news', name: 'News', space_type: 'blog' } as SpaceInfo
const row = { key: 'page-key', title: 'Characters', slug: 'cast', status: 'draft' }
beforeEach(() => api.listSpacePages.mockResolvedValue({ items: [row], total: 251 }))
afterEach(() => { vi.clearAllMocks(); vi.useRealTimers() })
const render = () => mount(SpacePagesSurface, { props: { scope, canCustomize: true }, global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })], stubs: { Teleport: true, RouterLink: { template: '<a><slot /></a>' } } } })
it('fetches bounded owner pages and uses server pagination', async () => {
  const wrapper = render()
  try {
    await flushPromises()
    expect(api.listSpacePages).toHaveBeenCalledWith('news', expect.objectContaining({ offset: 0, limit: 25 }), expect.any(AbortSignal))
    wrapper.getComponent(ListPagination).vm.$emit('update:page', 2); await flushPromises()
    expect(api.listSpacePages).toHaveBeenLastCalledWith('news', expect.objectContaining({ offset: 25, limit: 25 }), expect.any(AbortSignal))
    expect(wrapper.text()).toContain('/blogs/news/cast/')
  } finally { wrapper.unmount() }
})
it('rejects stale responses and aborts searches on unmount', async () => {
  vi.useFakeTimers()
  let resolve!: (value: unknown) => void
  api.listSpacePages.mockReturnValueOnce(new Promise(r => { resolve = r }))
  const wrapper = render()
  await wrapper.get('input').setValue('new')
  await vi.advanceTimersByTimeAsync(210); await flushPromises()
  resolve({ items: [{ ...row, title: 'Stale response' }], total: 1 }); await flushPromises()
  expect(wrapper.text()).not.toContain('Stale response')
  const signal = api.listSpacePages.mock.calls.at(-1)![2] as AbortSignal
  wrapper.unmount(); expect(signal.aborted).toBe(true)
})

it('resets a later page with one debounced search request', async () => {
  vi.useFakeTimers()
  const wrapper = render()
  try {
    await flushPromises()
    wrapper.getComponent(ListPagination).vm.$emit('update:page', 2); await flushPromises()
    api.listSpacePages.mockClear()
    await wrapper.get('input').setValue('Characters')
    expect(api.listSpacePages).not.toHaveBeenCalled()
    await vi.advanceTimersByTimeAsync(210); await flushPromises()
    expect(api.listSpacePages).toHaveBeenCalledTimes(1)
    expect(api.listSpacePages).toHaveBeenLastCalledWith('news', expect.objectContaining({ offset: 0, q: 'Characters' }), expect.any(AbortSignal))
  } finally { wrapper.unmount() }
})

it('duplicates within the active owner after choosing a new local path', async () => {
  api.createSpacePage.mockResolvedValue({ key: 'copy-key' })
  const wrapper = render()
  try {
    await flushPromises()
    await wrapper.get('button.row-actions').trigger('click')
    const duplicate = wrapper.findAll('button').find(b => b.text() === 'Duplicate')
    expect(duplicate).toBeDefined()
    await duplicate!.trigger('click')
    await wrapper.get('#new-space-page input[pattern]').setValue('cast-copy')
    await wrapper.get('#new-space-page').trigger('submit'); await flushPromises()
    expect(api.createSpacePage).toHaveBeenCalledWith('news', { title: 'Characters', slug: 'cast-copy', copy_from: 'page-key' })
    expect(push).toHaveBeenCalledWith('/s/news/pages/copy-key')
  } finally { wrapper.unmount() }
})

it('gives the new page path a pattern the browser can compile and apply', async () => {
  api.getSpacePageTemplates.mockResolvedValue([])
  const wrapper = render()
  try {
    await flushPromises()
    await wrapper.get('[data-testid="new-space-page"]').trigger('click'); await flushPromises()
    const pattern = wrapper.get('#new-space-page input[pattern]').attributes('pattern')!
    // Browsers compile `pattern` as `^(?:pattern)$` with the v flag, where an
    // unescaped `-` in a character class is a syntax error and the check is
    // skipped.
    const path = new RegExp(`^(?:${pattern})$`, 'v')
    expect(path.test('release-notes')).toBe(true)
    expect(path.test('Release_Notes-2')).toBe(true)
    expect(path.test('release notes')).toBe(false)
    expect(path.test('release/notes')).toBe(false)
  } finally { wrapper.unmount() }
})

it('draws a published page with the Published badge', async () => {
  api.listSpacePages.mockResolvedValue({ items: [{ ...row, status: 'published' }], total: 1 })
  const wrapper = render()
  try {
    await flushPromises()
    const badge = wrapper.findAll('span').find(span => span.text() === 'Published')!
    expect(badge.classes()).toContain('badge--published')
  } finally { wrapper.unmount() }
})

it.each([['draft', 'Draft', 'badge--draft'], ['changes', 'Unpublished changes', 'badge--warning']])('labels a %s page %s with %s', async (status, label, badgeClass) => {
  api.listSpacePages.mockResolvedValue({ items: [{ ...row, status }], total: 1 })
  const wrapper = render()
  try {
    await flushPromises()
    const badge = wrapper.findAll('span').find(span => span.text() === label)!
    expect(badge.classes()).toContain(badgeClass)
  } finally { wrapper.unmount() }
})
