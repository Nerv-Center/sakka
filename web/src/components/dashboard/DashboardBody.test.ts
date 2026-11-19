import { afterEach, describe, expect, it, vi } from 'vitest'
import { enableAutoUnmount, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import type { PostEntry } from '@/api/types'
import DashboardBody from './DashboardBody.vue'
import StatCard from '@/components/ui/StatCard.vue'
import Badge from '@/components/ui/Badge.vue'

vi.mock('@/composables/useLocale', () => ({
  useLocale: () => ({ formatDate: (d: string) => d }),
}))

enableAutoUnmount(afterEach)

function post(slug: string, fields: Partial<PostEntry> = {}): PostEntry {
  return {
    slug, title: slug, category: 'general', space: 'example',
    date: '2026-01-01', tags: [], draft: false, summary: null,
    content_type: 'post', publish_at: null, visibility: 'public',
    sticky: false, parent_category: null, parent_slug: null,
    license: null, cover: null, modified: null, last_editor: null,
    ...fields,
  } as PostEntry
}

function render(posts: PostEntry[]) {
  return mount(DashboardBody, {
    props: { posts, spaces: [], stats: null, loading: false },
    global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })] },
  })
}

describe('DashboardBody post counts', () => {
  it('counts a post scheduled for the future as Scheduled, not Published', () => {
    const w = render([
      post('scheduled', { publish_at: '2099-01-01T00:00:00Z' }),
      post('live'),
      post('went-live', { publish_at: '2020-01-01T00:00:00Z' }),
      post('private', { visibility: 'private' }),
      post('draft', { draft: true }),
    ])
    const cards = Object.fromEntries(
      w.findAllComponents(StatCard).map(card => [card.props('label'), card.props('value')]),
    )
    expect(cards).toEqual({
      'Total posts': 5,
      Published: 3,
      Scheduled: 1,
      Drafts: 1,
      Spaces: 0,
    })
  })

  it('labels a scheduled post in the recent list as Scheduled', () => {
    const w = render([post('scheduled', { publish_at: '2099-01-01T00:00:00Z' })])
    const badge = w.getComponent(Badge)
    expect(badge.props('variant')).toBe('scheduled')
    expect(badge.text()).toBe('Scheduled')
  })

  it('labels a draft, a scheduled post and a published post in the recent list', () => {
    const w = render([
      post('draft', { draft: true }),
      post('scheduled', { publish_at: '2099-01-01T00:00:00Z' }),
      post('published'),
    ])
    expect(w.findAllComponents(Badge).map(badge => [badge.props('variant'), badge.text()])).toEqual([
      ['draft', 'Draft'],
      ['scheduled', 'Scheduled'],
      ['published', 'Published'],
    ])
  })
})

describe('DashboardBody with a post state it does not know', () => {
  const unknown = () => post('archived', { status: { state: 'archived' } as unknown as PostEntry['status'] })
  it('counts the post in the total only', () => {
    const w = render([unknown(), post('live'), post('draft', { draft: true })])
    const cards = Object.fromEntries(w.findAllComponents(StatCard).map(card => [card.props('label'), card.props('value')]))
    expect(cards).toEqual({ 'Total posts': 3, Published: 1, Scheduled: 0, Drafts: 1, Spaces: 0 })
  })
  it('shows no state badge for it in the recent list', () => {
    const w = render([unknown(), post('live')])
    expect(w.findAllComponents(Badge).map(badge => [badge.props('variant'), badge.text()])).toEqual([['published', 'Published']])
  })
})
