import { describe, it, expect, beforeEach } from 'vitest'
import { useEditorState } from './useEditorState'
import type { PostFull } from '@/api/types'

const state = useEditorState()

beforeEach(() => {
  state.reset()
})

// ── clientSlugify ─────────────────────────────────────────────────

describe('clientSlugify', () => {
  it('converts basic ASCII to lowercase with hyphens', () => {
    expect(state.clientSlugify('Hello World')).toBe('hello-world')
  })

  it('strips accented characters', () => {
    expect(state.clientSlugify('cafe resume')).toBe('cafe-resume')
    expect(state.clientSlugify('cafe\u0301 re\u0301sume\u0301')).toBe('cafe-resume')
  })

  it('collapses multiple separators into one hyphen', () => {
    expect(state.clientSlugify('foo---bar')).toBe('foo-bar')
  })

  it('strips leading and trailing hyphens', () => {
    expect(state.clientSlugify('---hello---')).toBe('hello')
  })

  it('preserves numbers', () => {
    expect(state.clientSlugify('post-123-test')).toBe('post-123-test')
  })

  it('strips special characters', () => {
    expect(state.clientSlugify('hello@world!')).toBe('hello-world')
  })

  it('returns empty string for empty input', () => {
    expect(state.clientSlugify('')).toBe('')
  })

  it('strips unicode diacritics', () => {
    expect(state.clientSlugify('uber cool')).toBe('uber-cool')
    expect(state.clientSlugify('\u00FCber cool')).toBe('uber-cool')
  })

  it('returns empty string when input is all special chars', () => {
    expect(state.clientSlugify('@#$%')).toBe('')
  })
})

// ── postStatus ────────────────────────────────────────────────────

describe('postStatus', () => {
  it('returns "draft" when draft is true', () => {
    state.draft.value = true
    expect(state.postStatus.value).toBe('draft')
  })

  it('returns "published" when draft is false and no publishAt', () => {
    state.draft.value = false
    state.publishAt.value = null
    expect(state.postStatus.value).toBe('published')
  })

  it('returns "scheduled" when draft is false and publishAt is in the future', () => {
    state.draft.value = false
    const future = new Date()
    future.setFullYear(future.getFullYear() + 1)
    state.publishAt.value = future.toISOString()
    expect(state.postStatus.value).toBe('scheduled')
  })

  it('returns "published" when draft is false and publishAt is in the past', () => {
    state.draft.value = false
    const past = new Date('2020-01-01T00:00:00Z')
    state.publishAt.value = past.toISOString()
    expect(state.postStatus.value).toBe('published')
  })
})

// ── effectiveSlug ─────────────────────────────────────────────────

describe('effectiveSlug', () => {
  it('new post without manual edit: derives slug from title', () => {
    state.isNew.value = true
    state.slug.value = ''
    state.slugManuallyEdited.value = false
    state.title.value = 'My New Post'
    expect(state.effectiveSlug.value).toBe('my-new-post')
  })

  it('new post with manual edit: uses customSlug', () => {
    state.isNew.value = true
    state.slug.value = ''
    state.slugManuallyEdited.value = true
    state.customSlug.value = 'custom-override'
    state.title.value = 'Ignored Title'
    expect(state.effectiveSlug.value).toBe('custom-override')
  })

  it('editing existing post without slug edit: uses route slug', () => {
    state.slug.value = 'original-slug'
    state.slugEditing.value = false
    state.customSlug.value = 'ignored'
    expect(state.effectiveSlug.value).toBe('original-slug')
  })

  it('editing existing post with an open rename field: uses its own slug', () => {
    state.slug.value = 'original-slug'
    state.slugEditing.value = true
    state.customSlug.value = 'edited-slug'
    expect(state.effectiveSlug.value).toBe('original-slug')
  })
})

// ── init ──────────────────────────────────────────────────────────

describe('init', () => {
  it('sets space, category, and slug from params', () => {
    state.init({ space: 'blog', category: 'tech', slug: 'my-post' })
    expect(state.selectedSpace.value).toBe('blog')
    expect(state.selectedCategory.value).toBe('tech')
    expect(state.slug.value).toBe('my-post')
  })

  it('sets isNew to false when slug is provided', () => {
    state.init({ slug: 'existing-post' })
    expect(state.isNew.value).toBe(false)
  })

  it('sets isNew to true when no slug is provided', () => {
    state.init({ space: 'blog' })
    expect(state.isNew.value).toBe(true)
  })

  it('sets date to today in YYYY-MM-DD format', () => {
    state.init({})
    const today = new Date().toISOString().slice(0, 10)
    expect(state.date.value).toBe(today)
  })

  it('defaults missing params to empty strings', () => {
    state.init({})
    expect(state.selectedSpace.value).toBe('')
    expect(state.selectedCategory.value).toBe('')
    expect(state.slug.value).toBe('')
  })

  it('calls reset before applying params', () => {
    state.title.value = 'leftover'
    state.tags.value = ['stale']
    state.init({ space: 'wiki' })
    expect(state.title.value).toBe('')
    expect(state.tags.value).toEqual([])
  })
})

// ── loadPost ──────────────────────────────────────────────────────

describe('loadPost', () => {
  const fullPost: PostFull = {
    slug: 'api-slug',
    title: 'Test Title',
    date: '2026-01-15',
    tags: ['rust', 'web'],
    summary: 'A summary', byline: 'Aya',
    draft: false,
    publish_at: '2026-06-01T00:00:00Z',
    visibility: 'private',
    sticky: true,
    parent_category: 'guides',
    parent_slug: 'parent-post',
    license: 'MIT',
    cover: '/media/cover.webp',
    body: '# Hello\n\nBody text',
    content_type: 'post',
  }

  it('populates all fields from PostFull', () => {
    state.loadPost(fullPost, 'route-slug')
    expect(state.title.value).toBe('Test Title')
    expect(state.date.value).toBe('2026-01-15')
    expect(state.tags.value).toEqual(['rust', 'web'])
    expect(state.draft.value).toBe(false)
    expect(state.summary.value).toBe('A summary')
    expect(state.byline.value).toBe('Aya')
    expect(state.body.value).toBe('# Hello\n\nBody text')
    expect(state.slug.value).toBe('route-slug')
    expect(state.publishAt.value).toBe('2026-06-01T00:00:00Z')
    expect(state.visibility.value).toBe('private')
    expect(state.sticky.value).toBe(true)
    expect(state.parentCategory.value).toBe('guides')
    expect(state.parentSlug.value).toBe('parent-post')
    expect(state.license.value).toBe('MIT')
    expect(state.cover.value).toBe('/media/cover.webp')
  })

  it('tags array is a copy, not a reference', () => {
    state.loadPost(fullPost, 'route-slug')
    state.tags.value.push('extra')
    expect(fullPost.tags).toEqual(['rust', 'web'])
  })

  it('defaults optional fields correctly', () => {
    const minimalPost: PostFull = {
      slug: 'minimal',
      title: 'Minimal',
      date: '2026-03-29',
      tags: [],
      summary: null,
      draft: true,
      publish_at: null,
      visibility: 'public',
      sticky: false,
      body: '',
      content_type: 'post',
    }
    state.loadPost(minimalPost, 'minimal')
    expect(state.summary.value).toBe('')
    expect(state.byline.value).toBe('')
    expect(state.publishAt.value).toBeNull()
    expect(state.visibility.value).toBe('public')
    expect(state.sticky.value).toBe(false)
    expect(state.parentCategory.value).toBeNull()
    expect(state.parentSlug.value).toBeNull()
    expect(state.license.value).toBeNull()
    expect(state.cover.value).toBeNull()
  })
})

describe('scheduleBlocked', () => {
  const blocked: PostFull = {
    slug: 'a', title: 'A', date: '2026-01-15', tags: [], summary: null, draft: true, publish_at: '2026-12-26T09:00:00Z',
    visibility: 'public', sticky: false, body: '', content_type: 'post', schedule_blocked: true,
  }

  it('lasts until the form has another time or none', () => {
    state.loadPost(blocked, 'a')
    expect(state.scheduleBlocked.value).toBe(true)
    state.publishAt.value = '2027-01-01T09:00:00Z'
    expect(state.scheduleBlocked.value).toBe(false)
    state.publishAt.value = null
    expect(state.scheduleBlocked.value).toBe(false)
  })

  it('is off for a post the server does not name as blocked, and after a reset', () => {
    state.loadPost({ ...blocked, schedule_blocked: undefined }, 'a')
    expect(state.scheduleBlocked.value).toBe(false)
    state.loadPost(blocked, 'a')
    state.reset()
    expect(state.scheduleBlocked.value).toBe(false)
  })
})

// ── reset ─────────────────────────────────────────────────────────

describe('reset', () => {
  it('clears all state to defaults', () => {
    // Dirty everything
    state.title.value = 'dirty'
    state.summary.value = 'dirty'
    state.byline.value = 'Aya'
    state.tags.value = ['a', 'b']
    state.selectedSpace.value = 'blog'
    state.selectedCategory.value = 'tech'
    state.customSlug.value = 'custom'
    state.slugManuallyEdited.value = true
    state.slugEditing.value = true
    state.slug.value = 'some-slug'
    state.date.value = '2026-01-01'
    state.draft.value = false
    state.body.value = 'content'
    state.versionNote.value = 'v1'
    state.publishAt.value = '2026-06-01T00:00:00Z'
    state.visibility.value = 'private'
    state.sticky.value = true
    state.parentCategory.value = 'guides'
    state.parentSlug.value = 'parent'
    state.license.value = 'MIT'
    state.cover.value = '/cover.webp'
    state.allSpaces.value = [{ slug: 's', name: 'S', category_count: 0, description: null, theme: null, space_type: 'blog', layout: null, cover: null, visibility: 'public', default_visibility: null, default_license: null }]
    state.categories.value = [{ slug: 'c', name: 'C', description: null, icon: null, color: null, post_count: 0 }]
    state.allTags.value = [{ name: 't', count: 1 }]
    state.isNew.value = false

    state.reset()

    expect(state.title.value).toBe('')
    expect(state.summary.value).toBe('')
    expect(state.byline.value).toBe('')
    expect(state.tags.value).toEqual([])
    expect(state.selectedSpace.value).toBe('')
    expect(state.selectedCategory.value).toBe('')
    expect(state.customSlug.value).toBe('')
    expect(state.slugManuallyEdited.value).toBe(false)
    expect(state.slugEditing.value).toBe(false)
    expect(state.slug.value).toBe('')
    expect(state.date.value).toBe('')
    expect(state.draft.value).toBe(true)
    expect(state.body.value).toBe('')
    expect(state.versionNote.value).toBe('')
    expect(state.publishAt.value).toBeNull()
    expect(state.visibility.value).toBe('public')
    expect(state.sticky.value).toBe(false)
    expect(state.parentCategory.value).toBeNull()
    expect(state.parentSlug.value).toBeNull()
    expect(state.license.value).toBeNull()
    expect(state.cover.value).toBeNull()
    expect(state.allSpaces.value).toEqual([])
    expect(state.categories.value).toEqual([])
    expect(state.allTags.value).toEqual([])
    expect(state.isNew.value).toBe(true)
  })
})
