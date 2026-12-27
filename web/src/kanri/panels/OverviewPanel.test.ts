import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import type { PostEntry, SpaceInfo } from '@/api/types'
import Badge from '@/components/ui/Badge.vue'
import StatCard from '@/components/ui/StatCard.vue'
import OverviewPanel from './OverviewPanel.vue'

const postLists = vi.hoisted(() => ({ listEverySpacePost: vi.fn() }))
vi.mock('@/api/post-lists', () => postLists)
vi.mock('vue-router', () => ({ useRouter: () => ({ push: vi.fn() }) }))
vi.mock('@/composables/useLocale', () => ({ useLocale: () => ({ formatDate: (d: string) => d }) }))

enableAutoUnmount(afterEach)

const space = { slug: 'news', name: 'News', description: null, space_type: 'blog' } as SpaceInfo

function post(slug: string, fields: Partial<PostEntry> = {}): PostEntry {
  return {
    slug, title: slug, category: 'general', space: 'news',
    date: '2026-01-01', tags: [], draft: false, summary: null,
    content_type: 'post', publish_at: null, visibility: 'public',
    sticky: false, parent_category: null, parent_slug: null,
    license: null, cover: null, modified: null, last_editor: null,
    ...fields,
  } as PostEntry
}

async function render(posts: PostEntry[]) {
  postLists.listEverySpacePost.mockResolvedValue(posts)
  const wrapper = mount(OverviewPanel, {
    props: { space, role: 'admin', canWrite: true },
    global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })] },
  })
  await flushPromises()
  return wrapper
}

beforeEach(() => { vi.clearAllMocks() })

it('names the role instead of printing its id', async () => {
  postLists.listEverySpacePost.mockResolvedValue([])
  const wrapper = mount(OverviewPanel, {
    props: { space, role: 'space-admin', canWrite: true },
    global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })] },
  })
  await flushPromises()
  expect(wrapper.text()).toContain('Space admin')
  expect(wrapper.text()).not.toContain('space-admin')
})

describe('space overview recent posts', () => {
  it('labels a draft, a scheduled post and a published post', async () => {
    const wrapper = await render([
      post('draft', { draft: true }),
      post('scheduled', { publish_at: '2099-01-01T00:00:00Z' }),
      post('published'),
      post('went-live', { publish_at: '2020-01-01T00:00:00Z' }),
    ])
    expect(wrapper.findAllComponents({ name: 'StatCard' }).find(card => card.props('label') === 'Drafts')!.get('.text-2xl').classes()).toContain('text-admin-fg')
    expect(wrapper.findAllComponents(Badge).map(badge => [badge.props('variant'), badge.text()])).toEqual([
      ['draft', 'Draft'],
      ['scheduled', 'Scheduled'],
      ['published', 'Published'],
      ['published', 'Published'],
    ])
  })
})

describe('space overview invalid publish time', () => {
  it('labels the post with a warning badge and the stored value in its title', async () => {
    const badge = (await render([post('bad', { publish_at: 'soon' })])).getComponent(Badge)
    expect([badge.props('variant'), badge.text(), badge.attributes('title')])
      .toEqual(['warning', 'Invalid publish time', 'Stored value: soon'])
  })
})

describe('space overview blocked schedule', () => {
  it('labels the draft Schedule blocked and still counts it as a draft', async () => {
    const wrapper = await render([post('blocked', { draft: true, status: { state: 'scheduleBlocked', draftDiffers: false, liveChanged: false, scheduledFor: '2026-12-26T09:00:00Z', invalidPublishAt: null, draftSavedAt: null, live: null } })])
    const badge = wrapper.getComponent(Badge)
    expect([badge.props('variant'), badge.text(), badge.attributes('title')]).toEqual(['warning', 'Schedule blocked', undefined])
    expect(wrapper.findAllComponents(StatCard).map(card => card.props('value')).slice(0, 2)).toEqual([1, 1])
  })
})

describe('space overview counts', () => {
  it('does not count a live post with a saved draft as a draft', async () => {
    const wrapper = await render([
      post('live', { draft: true, status: { state: 'published', draftDiffers: true, liveChanged: false, scheduledFor: null, invalidPublishAt: null, draftSavedAt: 1, live: null } }),
      post('draft', { draft: true }),
    ])
    const drafts = wrapper.findAllComponents(StatCard).find(card => card.props('label') === 'Drafts')!
    expect(drafts.props('value')).toBe(1)
  })
})

describe('space overview header', () => {
  const described = { ...space, description: 'Company news' } as SpaceInfo
  async function mountWith(canWrite: boolean) {
    postLists.listEverySpacePost.mockResolvedValue([])
    const wrapper = mount(OverviewPanel, {
      props: { space: described, role: 'admin', canWrite },
      global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })] },
    })
    await flushPromises()
    return wrapper
  }

  it('is titled Overview with no slug, name or description', async () => {
    const wrapper = await mountWith(true)
    expect(wrapper.findAll('h1')).toHaveLength(1)
    expect(wrapper.get('h1').text()).toBe('Overview')
    expect(wrapper.text()).not.toContain('news /')
    expect(wrapper.text()).not.toContain('Company news')
    expect(wrapper.find('h2').exists()).toBe(false)
  })

  it('shows New post in the header only when the role can write', async () => {
    expect((await mountWith(true)).get('h1').element.parentElement!.parentElement!.textContent).toContain('New post')
    expect((await mountWith(false)).text()).not.toContain('New post')
  })
})
