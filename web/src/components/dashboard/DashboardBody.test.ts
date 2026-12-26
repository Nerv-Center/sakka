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

function render(posts: PostEntry[], blockedCount: number | null = 0) {
  return mount(DashboardBody, {
    props: { posts, blockedCount, spaces: [], stats: null, loading: false },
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

  it('shows the numbers of published posts and drafts in the normal text colour', () => {
    const cards = render([post('draft', { draft: true }), post('published')]).findAllComponents({ name: 'StatCard' })
    for (const label of ['Published', 'Drafts']) {
      expect(cards.find(card => card.props('label') === label)!.get('.text-2xl').classes(), label).toContain('text-admin-fg')
    }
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

describe('DashboardBody with an invalid publish time', () => {
  const cards = (w: ReturnType<typeof render>) => w.findAllComponents(StatCard).map(card => [card.props('label'), card.props('value')])
  it('counts the post in its own card, shown only above zero', () => {
    expect(cards(render([post('live')])).map(([label]) => label)).not.toContain('Invalid publish time')
    expect(cards(render([post('bad', { publish_at: '2099-06-01 09:00' }), post('live')]))).toEqual([
      ['Total posts', 2], ['Published', 1], ['Scheduled', 0], ['Drafts', 0], ['Invalid publish time', 1], ['Spaces', 0],
    ])
  })
  it('labels the post in the recent list with the stored value in its title', () => {
    const badge = render([post('bad', { publish_at: '2099-06-01 09:00' })]).getComponent(Badge)
    expect([badge.props('variant'), badge.text(), badge.attributes('title')])
      .toEqual(['warning', 'Invalid publish time', 'Stored value: 2099-06-01 09:00'])
  })
})

describe('DashboardBody with a blocked schedule', () => {
  const blocked = (slug: string) => post(slug, { draft: true, status: { state: 'scheduleBlocked', draftDiffers: false, liveChanged: false, scheduledFor: '2026-12-26T09:00:00Z', invalidPublishAt: null, draftSavedAt: null, live: null } })
  const cards = (w: ReturnType<typeof render>) => w.findAllComponents(StatCard).map(card => [card.props('label'), card.props('value')])
  it('shows the count of the server in its own card, only above zero', () => {
    expect(cards(render([post('live')])).map(([label]) => label)).not.toContain('Schedule blocked')
    const w = render([blocked('a'), post('live')], 12)
    expect(cards(w)).toEqual([
      ['Total posts', 2], ['Published', 1], ['Scheduled', 0], ['Drafts', 0], ['Schedule blocked', 12], ['Spaces', 0],
    ])
    expect(w.get('.grid').classes()).toContain('lg:grid-cols-6')
  })
  it('shows no card while the count is not known', () => {
    const w = render([blocked('a')], null)
    expect(w.findAllComponents(StatCard).map(card => card.props('label'))).not.toContain('Schedule blocked')
    expect(w.get('.grid').classes()).toContain('lg:grid-cols-5')
  })
  it('gives each of the two optional cards a column', () => {
    expect(render([post('bad', { publish_at: 'soon' })], 1).get('.grid').classes()).toContain('lg:grid-cols-7')
  })
  it('labels the post in the recent list, with no title', () => {
    const badge = render([blocked('a')], 1).getComponent(Badge)
    expect([badge.props('variant'), badge.text(), badge.attributes('title')]).toEqual(['warning', 'Schedule blocked', undefined])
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

describe('DashboardBody layout', () => {
  function renderWithStorage(showStorage: boolean) {
    return mount(DashboardBody, {
      props: { posts: [post('a')], blockedCount: 0, spaces: [], stats: {} as never, loading: false, showStorage },
      global: {
        plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })],
        stubs: { StorageWidget: true },
      },
    })
  }

  it('puts Storage in a column after Recent posts for admins', () => {
    const w = renderWithStorage(true)
    const row = w.get('.dash-split')
    expect(row.classes()).toContain('dash-split--storage')
    const order = Array.from(row.element.children, child => child.getAttribute('data-testid'))
    expect(order).toEqual(['dashboard-recent-posts', 'dashboard-storage'])
  })

  it('gives Recent posts the whole row without storage access', () => {
    const w = renderWithStorage(false)
    expect(w.get('.dash-split').classes()).not.toContain('dash-split--storage')
    expect(w.find('[data-testid="dashboard-storage"]').exists()).toBe(false)
  })
})
