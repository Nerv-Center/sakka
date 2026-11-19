import { beforeEach, describe, expect, it, vi } from 'vitest'
import { config, flushPromises, mount, type VueWrapper } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import { createMemoryHistory, createRouter } from 'vue-router'
import en from '@/i18n/locales/en.json'
import { listEveryReadablePost } from '@/api/post-lists'
import { getMediaUsage, listAdminMedia } from '@/api/media'
import type { AdminMediaEntry, MediaUsage } from '@/api/types'
import MediaPage from './MediaPage.vue'

vi.mock('@/api/client', () => ({
  listSpaces: vi.fn().mockResolvedValue([]),
  getEncodingCatalog: vi.fn(), createEncodingPreset: vi.fn(), submitEncodingJobs: vi.fn(),
}))
vi.mock('@/api/post-lists', () => ({ listEveryReadablePost: vi.fn(), listEverySpacePost: vi.fn().mockResolvedValue([]) }))
vi.mock('@/api/media', () => ({
  listAdminMedia: vi.fn(), getMediaConfig: vi.fn().mockResolvedValue({ backends: [{ name: 'local', type: 'local', path_style: false }], default_backend: 'local', s3_available: false }),
  getMediaUsage: vi.fn().mockResolvedValue([]), uploadMedia: vi.fn(), deleteMedia: vi.fn(), bulkDeleteMedia: vi.fn(), downloadMediaZip: vi.fn(), bulkMoveMedia: vi.fn(), setMediaVisibility: vi.fn(),
}))

const use = (slug: string, title: string): MediaUsage => ({ space: 'news', category: 'general', slug, title, in_draft: false })

function entry(filename: string, count: number, posts: MediaUsage[] = []): AdminMediaEntry {
  return { filename, content_type: 'image/png', size: 100, sha256: 'x', uploaded_at: 1, url: `/media/${filename}`,
    backend: 'local', backend_kind: 'local', is_private: false, used_in: { count, posts } }
}

const two = entry('two.png', 2, [use('first', 'First post'), use('second', 'Second post')])
const many = entry('many.png', 14, [use('first', 'First post'), use('second', 'Second post')])
const none = entry('none.png', 0)
const doc = entry('notes.pdf', 0)

async function render() {
  const router = createRouter({ history: createMemoryHistory(), routes: [
    { path: '/admin/media', component: MediaPage },
    { path: '/write/:space?/:category?/:slug?', component: { template: '<div />' } },
  ] })
  await router.push('/admin/media')
  await router.isReady()
  config.global.plugins = [createI18n({ legacy: false, locale: 'en', messages: { en } }), router]
  config.global.stubs = { teleport: true }
  const wrapper = mount(MediaPage)
  await flushPromises()
  return wrapper
}

const card = (wrapper: VueWrapper, name: string) => wrapper.findAll('.media-card').find(c => c.text().includes(name))!
const names = (wrapper: VueWrapper) => wrapper.findAll('.media-card').map(c => c.find('.text-xs.font-medium').text())
const notUsedPill = (wrapper: VueWrapper) => wrapper.findAll('button').find(b => b.text().startsWith('Not used'))!

describe('MediaPage usage', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    vi.mocked(listAdminMedia).mockResolvedValue([two, many, none, doc])
    vi.mocked(listEveryReadablePost).mockResolvedValue([
      { space: 'news', category: 'general', slug: 'first', title: 'First post' },
      { space: 'news', category: 'general', slug: 'second', title: 'Second post' },
    ] as never)
  })

  it('shows up to two titles as editor links', async () => {
    const wrapper = await render()
    const links = card(wrapper, 'two.png').findAll('a')
    expect(card(wrapper, 'two.png').text()).toContain('Used in')
    expect(links.map(a => [a.text(), a.attributes('href'), a.attributes('title')])).toEqual([
      ['First post', '/write/news/general/first', 'First post'],
      ['Second post', '/write/news/general/second', 'Second post'],
    ])
    await links[0]!.trigger('click')
    expect(getMediaUsage).not.toHaveBeenCalled()
  })

  it('shows Used in N posts and opens the usage list', async () => {
    vi.mocked(getMediaUsage).mockResolvedValue(Array.from({ length: 14 }, (_, i) => use(`p${i}`, `Post ${i}`)))
    const wrapper = await render()
    const button = card(wrapper, 'many.png').get('button')
    expect(button.text()).toBe('Used in 14 posts')
    await button.trigger('click')
    await flushPromises()
    expect(card(wrapper, 'many.png').classes()).toContain('ring-admin-accent')
    expect(getMediaUsage).toHaveBeenCalledWith('many.png')
    expect(wrapper.text()).toContain('many.png: used in 14 posts')
  })

  it('shows Not used', async () => {
    const wrapper = await render()
    expect(card(wrapper, 'none.png').text()).toContain('Not used')
    expect(card(wrapper, 'none.png').findAll('a')).toHaveLength(0)
  })

  it('Post narrows the grid to the files that post uses', async () => {
    const wrapper = await render()
    vi.mocked(listAdminMedia).mockResolvedValueOnce([two, many])
    const select = wrapper.get('[data-testid="media-post-filter"]')
    expect(select.text()).toContain('All posts')
    await select.trigger('focusin')
    await flushPromises()
    await select.get('button').trigger('click')
    await select.findAll('[role="option"]').find(o => o.text() === 'Second post')!.trigger('click')
    await flushPromises()
    expect(listAdminMedia).toHaveBeenLastCalledWith(undefined, undefined, { post: 'news/general/second' })
    expect(names(wrapper).sort()).toEqual(['many.png', 'two.png'])
  })

  it('Not used counts and filters the unused files', async () => {
    const wrapper = await render()
    expect(notUsedPill(wrapper).text()).toBe('Not used 2')
    await wrapper.findAll('button').find(b => b.text().startsWith('Images'))!.trigger('click')
    expect(notUsedPill(wrapper).text()).toBe('Not used 1')
    await notUsedPill(wrapper).trigger('click')
    expect(names(wrapper)).toEqual(['none.png'])
  })
})
