import { describe, it, expect, vi } from 'vitest'
import { createI18n } from 'vue-i18n'
import { mount, config } from '@vue/test-utils'
import en from '@/i18n/locales/en.json'
import PostsSectionBody, { postsSummary } from './PostsSectionBody.vue'
import type { SpaceSection, SpaceInfo, PostEntry } from '@/api/types'

const i18n = createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })
config.global.plugins = [i18n]
const t = (key: string, params?: Record<string, unknown>) => i18n.global.t(key, params ?? {})

const SPACES: SpaceInfo[] = [
  { slug: 'example', name: 'Example', space_type: 'blog', visibility: 'public', category_count: 0 },
  { slug: 'karryns-prison', name: "Karryn's Prison", space_type: 'blog', visibility: 'public', category_count: 0 },
]

function post(overrides: Partial<PostEntry>): PostEntry {
  return {
    slug: 'hello-world', title: 'Hello World', date: '2026-01-01', tags: [], summary: null,
    draft: false, content_type: 'post', publish_at: null, visibility: 'public', sticky: false,
    space: 'example', category: 'general',
    ...overrides,
  }
}

const POSTS: PostEntry[] = [
  post({ slug: 'hello-world', title: 'Hello World', space: 'example', category: 'general' }),
  post({ slug: 'endings-walkthrough', title: 'Endings Walkthrough', space: 'karryns-prison', category: 'walkthrough' }),
  post({ slug: 'traits', title: 'Traits', space: 'example', category: 'general' }),
]

const LAYOUT_FIELD = { name: 'layout', label: 'Layout', field_type: 'preset', default: 'cards', options: [] }

function mountBody(modelValue: SpaceSection, extra: Record<string, unknown> = {}) {
  return mount(PostsSectionBody, {
    props: {
      modelValue, posts: POSTS, spaces: SPACES, layoutField: LAYOUT_FIELD, theme: 'vanilla-base',
      ...extra,
    },
  })
}

function lastEmitted(w: ReturnType<typeof mountBody>): SpaceSection {
  const emitted = w.emitted('update:modelValue')!
  return emitted.at(-1)![0] as SpaceSection
}

describe('PostsSectionBody', () => {
  it('labels an unlimited post count without translation warnings', () => {
    const warn = vi.spyOn(console, 'warn').mockImplementation(() => {})
    const w = mountBody({ type: 'posts', source: 'recent' }, { allowAll: true })
    try {
      expect(w.get('[data-testid="posts-count-input"]').attributes('placeholder')).toBe('All')
      expect(warn.mock.calls.filter(([message]) => String(message).includes('[intlify]'))).toEqual([])
    } finally { w.unmount(); warn.mockRestore() }
  })

  it('mode switch writes source and swaps the rendered body', async () => {
    const w = mountBody({ type: 'posts', source: 'recent' })
    expect(w.find('[data-testid="posts-recent-body"]').exists()).toBe(true)
    expect(w.find('[data-testid="posts-picked-body"]').exists()).toBe(false)

    await w.find('[data-testid="posts-mode-featured"]').trigger('click')
    expect(lastEmitted(w).source).toBe('featured')

    // The component is controlled — re-drive modelValue like SectionsEditor would.
    await w.setProps({ modelValue: { type: 'posts', source: 'featured', slugs: [] } })
    expect(w.find('[data-testid="posts-picked-body"]').exists()).toBe(true)
    expect(w.find('[data-testid="posts-recent-body"]').exists()).toBe(false)
    w.unmount()
  })

  it('switching modes preserves the inactive mode\'s fields instead of clearing them', async () => {
    // setSource() spreads {...modelValue, source} — count/space from Recent
    // must survive a round trip through Featured and back, same as the
    // generic renderer's show_when hides a field without deleting its value.
    const w = mountBody({ type: 'posts', source: 'recent', count: 15, space: 'karryns-prison' })

    await w.find('[data-testid="posts-mode-featured"]').trigger('click')
    let next = lastEmitted(w)
    expect(next.source).toBe('featured')
    expect(next.count).toBe(15)
    expect(next.space).toBe('karryns-prison')

    // Re-drive modelValue like SectionsEditor would, then switch back.
    await w.setProps({ modelValue: next })
    await w.find('[data-testid="posts-mode-recent"]').trigger('click')
    next = lastEmitted(w)
    expect(next.source).toBe('recent')
    expect(next.count).toBe(15)
    expect(next.space).toBe('karryns-prison')
    w.unmount()
  })

  it('does not re-emit when clicking the already-active tile', async () => {
    const w = mountBody({ type: 'posts', source: 'recent' })
    await w.find('[data-testid="posts-mode-recent"]').trigger('click')
    expect(w.emitted('update:modelValue')).toBeFalsy()
    w.unmount()
  })

  it('recent inputs write count and space', async () => {
    const w = mountBody({ type: 'posts', source: 'recent', count: 6 })

    await w.find('[data-testid="posts-count-input"]').setValue('10')
    expect(lastEmitted(w).count).toBe(10)

    await w.find('[data-testid="posts-space-select"]').setValue('karryns-prison')
    expect(lastEmitted(w).space).toBe('karryns-prison')
    w.unmount()
  })

  it('clearing the count input deletes the key (absent = engine default 6)', async () => {
    const w = mountBody({ type: 'posts', source: 'recent', count: 10 })
    await w.find('[data-testid="posts-count-input"]').setValue('')
    const next = lastEmitted(w)
    expect(Object.prototype.hasOwnProperty.call(next, 'count')).toBe(false)
    w.unmount()
  })

  it('clearing the space select deletes the key rather than sending an empty string', async () => {
    // An empty string would make the engine's `space.slug == ""` filter match
    // nothing at all, instead of skipping the filter — see render/pages.rs.
    const w = mountBody({ type: 'posts', source: 'recent', space: 'example' })
    await w.find('[data-testid="posts-space-select"]').setValue('')
    const next = lastEmitted(w)
    expect(Object.prototype.hasOwnProperty.call(next, 'space')).toBe(false)
    w.unmount()
  })

  it('tray renders resolved titles and "space · category" meta', () => {
    const w = mountBody({ type: 'posts', source: 'featured', slugs: ['example/general/hello-world'] })
    const row = w.find('[data-testid="posts-pick-row"]')
    expect(row.text()).toContain('Hello World')
    expect(row.text()).toContain('Example')
    expect(row.text()).toContain('general')
    w.unmount()
  })

  it('reorder (move down) mutates slugs order', async () => {
    const w = mountBody({
      type: 'posts', source: 'featured',
      slugs: ['example/general/hello-world', 'example/general/traits'],
    })
    await w.find('[title="Move down"]').trigger('click')
    expect(lastEmitted(w).slugs).toEqual(['example/general/traits', 'example/general/hello-world'])
    w.unmount()
  })

  it('remove drops the slug at that index', async () => {
    const w = mountBody({
      type: 'posts', source: 'featured',
      slugs: ['example/general/hello-world', 'example/general/traits'],
    })
    await w.findAll('[title="Remove"]')[0]!.trigger('click')
    expect(lastEmitted(w).slugs).toEqual(['example/general/traits'])
    w.unmount()
  })

  it('a slug not found in the posts list renders the raw slug with a not-found hint instead of breaking', () => {
    const w = mountBody({ type: 'posts', source: 'featured', slugs: ['ghost-space/ghost-cat/ghost-post'] })
    expect(() => w.html()).not.toThrow()
    const row = w.find('[data-testid="posts-pick-row"]')
    expect(row.text()).toContain('ghost-space/ghost-cat/ghost-post')
    expect(w.find('[data-testid="posts-pick-not-found"]').exists()).toBe(true)
    w.unmount()
  })

  describe('the "+ Add a post…" picker', () => {
    it('opens on click and excludes already-picked posts even with an empty query', async () => {
      const w = mountBody({ type: 'posts', source: 'featured', slugs: ['example/general/hello-world'] })
      await w.find('[data-testid="posts-add-pick"]').trigger('click')
      const hits = w.findAll('[data-testid="posts-picker-hit"]')
      expect(hits.some(h => h.text().includes('Hello World'))).toBe(false)
      expect(hits.some(h => h.text().includes('Traits'))).toBe(true)
      w.unmount()
    })

    it('filters across title, resolved space name, and category', async () => {
      const w = mountBody({ type: 'posts', source: 'featured', slugs: [] })
      await w.find('[data-testid="posts-add-pick"]').trigger('click')
      const input = w.find('[data-testid="posts-picker-input"]')

      await input.setValue('trait') // title
      expect(w.findAll('[data-testid="posts-picker-hit"]')).toHaveLength(1)
      expect(w.find('[data-testid="posts-picker-hit"]').text()).toContain('Traits')

      await input.setValue('karryn') // resolved space name, not the raw slug
      expect(w.findAll('[data-testid="posts-picker-hit"]')).toHaveLength(1)
      expect(w.find('[data-testid="posts-picker-hit"]').text()).toContain('Endings Walkthrough')

      await input.setValue('general') // category — matches two posts
      expect(w.findAll('[data-testid="posts-picker-hit"]')).toHaveLength(2)
      w.unmount()
    })

    it('enter adds the highlighted hit to the tray, in order, and keeps the picker open', async () => {
      const w = mountBody({ type: 'posts', source: 'featured', slugs: ['example/general/hello-world'] })
      await w.find('[data-testid="posts-add-pick"]').trigger('click')
      await w.find('[data-testid="posts-picker-input"]').setValue('walkthrough')

      await w.find('[data-testid="posts-picker-input"]').trigger('keydown', { key: 'Enter' })

      expect(lastEmitted(w).slugs).toEqual([
        'example/general/hello-world',
        'karryns-prison/walkthrough/endings-walkthrough',
      ])
      expect(w.find('[data-testid="posts-picker"]').exists()).toBe(true)
      w.unmount()
    })
  })

  describe('shared settings', () => {
    it('title placeholder follows the source', async () => {
      const w = mountBody({ type: 'posts', source: 'recent' })
      expect(w.find('[data-testid="posts-title-input"]').attributes('placeholder')).toBe('Recent Posts (default)')

      await w.setProps({ modelValue: { type: 'posts', source: 'featured', slugs: [] } })
      expect(w.find('[data-testid="posts-title-input"]').attributes('placeholder')).toBe('Featured (default)')
      w.unmount()
    })

    it('editing the title emits the raw value', async () => {
      const w = mountBody({ type: 'posts', source: 'recent' })
      await w.find('[data-testid="posts-title-input"]').setValue('My Custom Heading')
      expect(lastEmitted(w).title).toBe('My Custom Heading')
      w.unmount()
    })
  })
})

describe('postsSummary', () => {
  it('recent: shows the count and the resolved space name', () => {
    const sec: SpaceSection = { type: 'posts', source: 'recent', count: 6, space: 'karryns-prison' }
    expect(postsSummary(sec, SPACES, t)).toBe("· newest 6, Karryn's Prison")
  })

  it('recent: falls back to the raw slug when the space is not in the list', () => {
    const sec: SpaceSection = { type: 'posts', source: 'recent', count: 3, space: 'ghost-space' }
    expect(postsSummary(sec, SPACES, t)).toBe('· newest 3, ghost-space')
  })

  it('recent: defaults to count 6 and "all spaces" when unset', () => {
    const sec: SpaceSection = { type: 'posts', source: 'recent' }
    expect(postsSummary(sec, SPACES, t)).toBe('· newest 6, all spaces')
  })

  it('featured: shows the picked count', () => {
    const sec: SpaceSection = { type: 'posts', source: 'featured', slugs: ['a/b/c', 'd/e/f'] }
    expect(postsSummary(sec, SPACES, t)).toBe('· 2 picked')
  })

  it('featured: zero when slugs is absent', () => {
    const sec: SpaceSection = { type: 'posts', source: 'featured' }
    expect(postsSummary(sec, SPACES, t)).toBe('· 0 picked')
  })

  it('an unknown/garbage source clamps to recent, mirroring the engine', () => {
    const sec: SpaceSection = { type: 'posts', source: 'nonsense' }
    expect(postsSummary(sec, SPACES, t)).toBe('· newest 6, all spaces')
  })
})
