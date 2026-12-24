import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest'
import { ref } from 'vue'
import { useDraftAutosave } from './useDraftAutosave'
import type { StoredState } from './useEditorState'
import { applyEditorForm, readEditorForm } from '@/editor/editor-form'

function makeFields(overrides: Record<string, unknown> = {}) {
  return {
    title: ref(''),
    body: ref(''),
    tags: ref<string[]>([]),
    summary: ref(''), byline: ref(''),
    draft: ref(true),
    date:ref(''), publishAt:ref<string|null>(null), visibility:ref('public'), sticky:ref(false),
    parentCategory:ref<string|null>(null), parentSlug:ref<string|null>(null), license:ref<string|null>(null), cover:ref<string|null>(null),
    customSlug:ref(''), slugEditing:ref(false), slugManuallyEdited:ref(false), versionNote:ref(''),
    slug: ref(''),
    selectedSpace: ref(''),
    selectedCategory: ref(''),
    isNew: ref(true),
    stored: ref<StoredState | null>(null),
    unconfirmed: ref<StoredState[]>([]),
    limitedEditing: ref(false),
    isPublic: () => false,
    savesItself: () => false,
    editorView: ref(null),
    ...overrides,
  }
}

function createLocalStorageMock(): Storage {
  const store = new Map<string, string>()
  return {
    getItem: (key: string) => store.get(key) ?? null,
    setItem: (key: string, value: string) => { store.set(key, String(value)) },
    removeItem: (key: string) => { store.delete(key) },
    clear: () => { store.clear() },
    get length() { return store.size },
    key: (index: number) => [...store.keys()][index] ?? null,
  }
}

describe('useDraftAutosave', () => {
  beforeEach(() => {
    vi.stubGlobal('localStorage', createLocalStorageMock())
    vi.useFakeTimers()
  })

  afterEach(() => {
    vi.useRealTimers()
    vi.unstubAllGlobals()
  })

  it('recovers byline changes and accepts older drafts without a byline', () => {
    const fields = makeFields({ byline: ref('Aya') })
    const autosave = useDraftAutosave(fields, { accountId: 'tester' })
    autosave.persistDraft()
    fields.byline.value = ''
    autosave.loadDraft()
    expect(fields.byline.value).toBe('Aya')
    const legacy = JSON.parse(localStorage.getItem(autosave.draftKey())!)
    delete legacy.byline
    localStorage.setItem(autosave.draftKey(), JSON.stringify(legacy))
    fields.byline.value = 'Current author'
    autosave.loadDraft()
    expect(fields.byline.value).toBe('Current author')
  })

  it.each(['opened', 'restored'])('takes only what may be changed from a copy that is %s for a post changed in part', (way) => {
    const fields = makeFields({ slug: ref('due'), selectedSpace: ref('home'), selectedCategory: ref('general'), isNew: ref(false), draft: ref(false), stored: ref({ draft: false, publishAt: null, visibility: 'public' }) })
    const autosave = useDraftAutosave(fields, { accountId: 'tester' })
    const stored = readEditorForm(fields)
    const copy = {
      title: 'Edited', body: 'Edited text', tags: ['new'], summary: 'New', byline: 'Aya', draft: true, date: '2026-01-02', publishAt: '2100-01-01T09:00:00Z',
      visibility: 'private', sticky: true, parentCategory: 'general', parentSlug: 'up', license: 'Own terms', cover: '/a.png',
      customSlug: 'other', slugEditing: true, slugManuallyEdited: true, versionNote: 'Why',
    }
    applyEditorForm(fields, copy)
    autosave.persistDraft()
    applyEditorForm(fields, stored)
    fields.limitedEditing.value = true
    if (way === 'restored') autosave.setServerHash('Another', 'text')
    autosave.loadDraft()
    if (way === 'restored') autosave.restoreDraft()
    const { title, body, draft, publishAt, versionNote } = copy
    expect(readEditorForm(fields)).toEqual({ ...stored, title, body, draft, publishAt, versionNote })
  })

  // ── draftKey ──────────────────────────────────────────────────────

  describe('draftKey', () => {
    it('returns space/category/slug key when all three are set', () => {
      const fields = makeFields({
        slug: ref('my-post'),
        selectedSpace: ref('blog'),
        selectedCategory: ref('tech'),
      })
      const { draftKey } = useDraftAutosave(fields, { accountId: 'tester' })
      expect(draftKey()).toBe('sakka:draft:v2:tester:blog/tech/my-post')
    })

    it('returns "sakka:draft:v2:tester:new" when slug is empty', () => {
      const fields = makeFields()
      const { draftKey } = useDraftAutosave(fields, { accountId: 'tester' })
      expect(draftKey()).toBe('sakka:draft:v2:tester:new')
    })

    it('returns "sakka:draft:v2:tester:new" when space is missing', () => {
      const fields = makeFields({
        slug: ref('my-post'),
        selectedCategory: ref('tech'),
      })
      const { draftKey } = useDraftAutosave(fields, { accountId: 'tester' })
      expect(draftKey()).toBe('sakka:draft:v2:tester:new')
    })

    it('returns "sakka:draft:v2:tester:new" when category is missing', () => {
      const fields = makeFields({
        slug: ref('my-post'),
        selectedSpace: ref('blog'),
      })
      const { draftKey } = useDraftAutosave(fields, { accountId: 'tester' })
      expect(draftKey()).toBe('sakka:draft:v2:tester:new')
    })

    it('returns per-(space, category) key when slug is empty but space+cat are set', () => {
      // Regression: this is the new-in-space session key. Without this scoping,
      // concurrent new-post drafts in different spaces collide on a single
      // shared key and cross-contaminate each other.
      const fields = makeFields({
        selectedSpace: ref('wiki'),
        selectedCategory: ref('guides'),
      })
      const { draftKey } = useDraftAutosave(fields, { accountId: 'tester' })
      expect(draftKey()).toBe('sakka:draft:v2:tester:new:wiki/guides')
    })
  })

  // ── persistDraft + loadDraft round-trip ───────────────────────────

  describe('persistDraft + loadDraft round-trip', () => {
    it('persists then restores all fields on a new post', () => {
      const fields = makeFields()
      const autosave = useDraftAutosave(fields, { accountId: 'tester' })

      fields.title.value = 'Draft Title'
      fields.body.value = 'Draft body content'
      fields.tags.value = ['rust', 'wasm']
      fields.summary.value = 'A summary'
      fields.draft.value = false

      autosave.scheduleAutosave()
      vi.advanceTimersByTime(2000)

      // Reset fields to blank
      fields.title.value = ''
      fields.body.value = ''
      fields.tags.value = []
      fields.summary.value = ''
      fields.draft.value = true

      autosave.loadDraft()

      expect(fields.title.value).toBe('Draft Title')
      expect(fields.body.value).toBe('Draft body content')
      expect(fields.tags.value).toEqual(['rust', 'wasm'])
      expect(fields.summary.value).toBe('A summary')
      expect(fields.draft.value).toBe(false)
    })

    it('persists space/category for new posts (no slug) under per-space key', () => {
      const fields = makeFields({
        selectedSpace: ref('wiki'),
        selectedCategory: ref('guides'),
      })
      const autosave = useDraftAutosave(fields, { accountId: 'tester' })

      fields.title.value = 'New Guide'
      autosave.scheduleAutosave()
      vi.advanceTimersByTime(2000)

      // New-post drafts now key on (space, category) so concurrent new-post
      // sessions in different spaces don't collide on a single shared key.
      const stored = JSON.parse(localStorage.getItem('sakka:draft:v2:tester:new:wiki/guides')!)
      expect(stored.space).toBe('wiki')
      expect(stored.category).toBe('guides')
    })

    it('omits space/category for existing posts (slug set)', () => {
      const fields = makeFields({
        slug: ref('existing-post'),
        selectedSpace: ref('blog'),
        selectedCategory: ref('tech'),
      })
      const autosave = useDraftAutosave(fields, { accountId: 'tester' })

      fields.title.value = 'Existing Post'
      autosave.scheduleAutosave()
      vi.advanceTimersByTime(2000)

      const stored = JSON.parse(
        localStorage.getItem('sakka:draft:v2:tester:blog/tech/existing-post')!,
      )
      expect(stored.space).toBeUndefined()
      expect(stored.category).toBeUndefined()
    })
  })

  // ── loadDraft ─────────────────────────────────────────────────────

  describe('loadDraft', () => {
    it('does nothing when no draft is stored', () => {
      const fields = makeFields({ title: ref('Original') })
      const autosave = useDraftAutosave(fields, { accountId: 'tester' })

      autosave.loadDraft()

      expect(fields.title.value).toBe('Original')
    })

    it('restores all fields including space/category for new posts', () => {
      const draftData = {
        title: 'Saved Title',
        body: 'Saved body',
        tags: ['tag1', 'tag2'],
        summary: 'Saved summary',
        draft: false,
        space: 'wiki',
        category: 'tutorials',
        serverHash: '',
        timestamp: 1000,
      }
      localStorage.setItem('sakka:draft:v2:tester:new', JSON.stringify(draftData))

      const fields = makeFields()
      const autosave = useDraftAutosave(fields, { accountId: 'tester' })
      autosave.loadDraft()

      expect(fields.title.value).toBe('Saved Title')
      expect(fields.body.value).toBe('Saved body')
      expect(fields.tags.value).toEqual(['tag1', 'tag2'])
      expect(fields.summary.value).toBe('Saved summary')
      expect(fields.draft.value).toBe(false)
      expect(fields.selectedSpace.value).toBe('wiki')
      expect(fields.selectedCategory.value).toBe('tutorials')
    })

    it('does not overwrite URL-derived space/category when loading a draft', () => {
      // Regression: defensive guard against a draft whose stored
      // space/category disagrees with the URL-derived values the caller has
      // already supplied. URL params win — the draft restore is purely
      // additive for fields the caller hasn't already filled in.
      const draftData = {
        title: 'Some Draft',
        body: 'body',
        tags: [],
        summary: '',
        draft: true,
        space: 'OLD-SPACE',  // Stale data from a previous session
        category: 'OLD-CAT',
        serverHash: '',
        timestamp: 1000,
      }
      // Place the draft under the key the new logic will read for this
      // (URL-set) (space-b, cat-b) session — `sakka:draft:v2:tester:new:space-b/cat-b`.
      localStorage.setItem('sakka:draft:v2:tester:new:space-b/cat-b', JSON.stringify(draftData))

      const fields = makeFields({
        selectedSpace: ref('space-b'),
        selectedCategory: ref('cat-b'),
      })
      const autosave = useDraftAutosave(fields, { accountId: 'tester' })
      autosave.loadDraft()

      // Title still restores (the body of the in-progress work is preserved).
      expect(fields.title.value).toBe('Some Draft')

      // But the URL-set space/category must NOT be clobbered by the draft's
      // stored values — the URL is authoritative.
      expect(fields.selectedSpace.value).toBe('space-b')
      expect(fields.selectedCategory.value).toBe('cat-b')
    })

    it('removes draft when existing post has matching hash and same content', () => {
      const fields = makeFields({
        slug: ref('post-1'),
        selectedSpace: ref('blog'),
        selectedCategory: ref('tech'),
        isNew: ref(false),
      })
      const autosave = useDraftAutosave(fields, { accountId: 'tester' })

      // Set server hash from known content
      autosave.setServerHash('Title', 'Body')

      // Populate fields with the same content the draft will contain
      fields.title.value = 'Title'
      fields.body.value = 'Body'
      fields.tags.value = ['a']
      fields.summary.value = 'Sum'
      fields.draft.value = true

      // Persist draft (matches current fields exactly)
      autosave.scheduleAutosave()
      vi.advanceTimersByTime(2000)

      const key = 'sakka:draft:v2:tester:blog/tech/post-1'
      expect(localStorage.getItem(key)).not.toBeNull()

      // Load should detect identical content and remove the draft
      autosave.loadDraft()
      expect(localStorage.getItem(key)).toBeNull()
    })

    it('updates fields when existing post has matching hash but different content', () => {
      const fields = makeFields({
        slug: ref('post-1'),
        selectedSpace: ref('blog'),
        selectedCategory: ref('tech'),
        isNew: ref(false),
      })
      const autosave = useDraftAutosave(fields, { accountId: 'tester' })

      autosave.setServerHash('Title', 'Body')

      // Persist a draft with specific content
      fields.title.value = 'Edited Title'
      fields.body.value = 'Edited Body'
      fields.tags.value = ['changed']
      fields.summary.value = 'Edited summary'
      fields.draft.value = false

      autosave.scheduleAutosave()
      vi.advanceTimersByTime(2000)

      // Now change fields to something different (simulating server load)
      fields.title.value = 'Title'
      fields.body.value = 'Body'
      fields.tags.value = ['original']
      fields.summary.value = 'Original summary'
      fields.draft.value = true

      autosave.loadDraft()

      expect(fields.title.value).toBe('Edited Title')
      expect(fields.body.value).toBe('Edited Body')
      expect(fields.tags.value).toEqual(['changed'])
      expect(fields.summary.value).toBe('Edited summary')
      expect(fields.draft.value).toBe(true)
    })

    it('sets pendingDraft when serverHash does not match (no field update)', () => {
      const fields = makeFields({
        slug: ref('post-1'),
        selectedSpace: ref('blog'),
        selectedCategory: ref('tech'),
        isNew: ref(false),
      })
      const autosave = useDraftAutosave(fields, { accountId: 'tester' })

      // Set one hash, then store a draft with that hash
      autosave.setServerHash('Old Title', 'Old Body')
      fields.title.value = 'Draft Title'
      fields.body.value = 'Draft Body'

      autosave.scheduleAutosave()
      vi.advanceTimersByTime(2000)

      // Change the server hash (simulating server-side edit)
      autosave.setServerHash('New Title', 'New Body')

      // Reset fields to server values
      fields.title.value = 'New Title'
      fields.body.value = 'New Body'

      autosave.loadDraft()

      // Fields should NOT be overwritten
      expect(fields.title.value).toBe('New Title')
      expect(fields.body.value).toBe('New Body')

      // Instead, pendingDraft should be set
      expect(autosave.pendingDraft.value).not.toBeNull()
      expect(autosave.pendingDraft.value!.title).toBe('Draft Title')
      expect(autosave.pendingDraft.value!.body).toBe('Draft Body')
    })

    it('does not crash or destroy corrupted recovery data', () => {
      localStorage.setItem('sakka:draft:v2:tester:new', '{not valid json!!!')
      const fields = makeFields()
      const autosave = useDraftAutosave(fields, { accountId: 'tester' })

      expect(() => autosave.loadDraft()).not.toThrow()
      expect(localStorage.getItem('sakka:draft:v2:tester:new')).toBe('{not valid json!!!')
    })
  })

  describe('dropOwnCopy', () => {
    const page = () => makeFields({ slug: ref('due'), selectedSpace: ref('home'), selectedCategory: ref('general'), isNew: ref(false) })

    it('removes the copy that this page wrote or took', () => {
      const first = useDraftAutosave(page(), { accountId: 'tester' })
      first.persistDraft()
      first.dropOwnCopy()
      expect(localStorage).toHaveLength(0)
      const fields = page()
      fields.title.value = 'Edited'
      useDraftAutosave(fields, { accountId: 'tester' }).persistDraft()
      const second = useDraftAutosave(page(), { accountId: 'tester' })
      second.setServerHash('Another', 'text')
      second.loadDraft()
      second.restoreDraft()
      second.dropOwnCopy()
      expect(localStorage).toHaveLength(0)
    })

    it('keeps a copy that is still offered or that another tab wrote', () => {
      const fields = page()
      const other = useDraftAutosave(fields, { accountId: 'tester' })
      const mine = useDraftAutosave(page(), { accountId: 'tester' })
      mine.persistDraft()
      fields.title.value = 'Edited'
      other.persistDraft()
      mine.dropOwnCopy()
      expect(localStorage).toHaveLength(1)
      const offered = useDraftAutosave(page(), { accountId: 'tester' })
      offered.setServerHash('Another', 'text')
      offered.loadDraft()
      offered.dropOwnCopy()
      expect(localStorage).toHaveLength(1)
    })
  })

  // ── setServerHash ─────────────────────────────────────────────────

  describe('setServerHash', () => {
    it('is deterministic (same inputs produce same hash)', () => {
      const fields1 = makeFields({ isNew: ref(false), slug: ref('a'), selectedSpace: ref('s'), selectedCategory: ref('c') })
      const fields2 = makeFields({ isNew: ref(false), slug: ref('a'), selectedSpace: ref('s'), selectedCategory: ref('c') })
      const a1 = useDraftAutosave(fields1, { accountId: 'tester' })
      const a2 = useDraftAutosave(fields2, { accountId: 'tester' })

      a1.setServerHash('Title', 'Body')
      a2.setServerHash('Title', 'Body')

      // Persist both, they should produce identical serverHash in storage
      fields1.title.value = 'x'
      fields2.title.value = 'x'
      a1.scheduleAutosave()
      a2.scheduleAutosave()
      vi.advanceTimersByTime(2000)

      const stored1 = JSON.parse(localStorage.getItem('sakka:draft:v2:tester:s/c/a')!)
      // Second autosave overwrites the same key, so read before it fires
      // Instead, verify via the matching-hash load path
      const hash1 = stored1.serverHash

      // Re-create and set same hash — load should find matching hash
      const fields3 = makeFields({ isNew: ref(false), slug: ref('b'), selectedSpace: ref('s'), selectedCategory: ref('c') })
      const a3 = useDraftAutosave(fields3, { accountId: 'tester' })
      a3.setServerHash('Title', 'Body')
      fields3.title.value = 'x'
      a3.scheduleAutosave()
      vi.advanceTimersByTime(2000)

      const stored3 = JSON.parse(localStorage.getItem('sakka:draft:v2:tester:s/c/b')!)
      expect(stored3.serverHash).toBe(hash1)
    })

    it('produces different hashes for different inputs', () => {
      const fieldsA = makeFields({ slug: ref('a'), selectedSpace: ref('s'), selectedCategory: ref('c') })
      const fieldsB = makeFields({ slug: ref('b'), selectedSpace: ref('s'), selectedCategory: ref('c') })
      const a = useDraftAutosave(fieldsA, { accountId: 'tester' })
      const b = useDraftAutosave(fieldsB, { accountId: 'tester' })

      a.setServerHash('Title A', 'Body A')
      b.setServerHash('Title B', 'Body B')

      fieldsA.title.value = 'x'
      fieldsB.title.value = 'x'
      a.scheduleAutosave()
      b.scheduleAutosave()
      vi.advanceTimersByTime(2000)

      const storedA = JSON.parse(localStorage.getItem('sakka:draft:v2:tester:s/c/a')!)
      const storedB = JSON.parse(localStorage.getItem('sakka:draft:v2:tester:s/c/b')!)
      expect(storedA.serverHash).not.toBe(storedB.serverHash)
    })
  })

  // ── clearDraft ────────────────────────────────────────────────────

  describe('clearDraft', () => {
    it('removes only the requested document draft', () => {
      const fields = makeFields({
        slug: ref('post-1'),
        selectedSpace: ref('blog'),
        selectedCategory: ref('tech'),
      })
      const autosave = useDraftAutosave(fields, { accountId: 'tester' })

      localStorage.setItem('sakka:draft:v2:tester:blog/tech/post-1', '{"test":true}')
      localStorage.setItem('sakka:draft:v2:tester:new', '{"test":true}')

      autosave.clearDraft()

      expect(localStorage.getItem('sakka:draft:v2:tester:blog/tech/post-1')).toBeNull()
      expect(localStorage.getItem('sakka:draft:v2:tester:new')).not.toBeNull()
    })
  })

  // ── discardDraft ──────────────────────────────────────────────────

  describe('discardDraft', () => {
    it('clears pendingDraft and removes draft from localStorage', () => {
      const fields = makeFields({
        slug: ref('post-1'),
        selectedSpace: ref('blog'),
        selectedCategory: ref('tech'),
        isNew: ref(false),
      })
      const autosave = useDraftAutosave(fields, { accountId: 'tester' })

      // Set up a stale-hash scenario so loadDraft sets pendingDraft
      autosave.setServerHash('Old', 'Old')
      fields.title.value = 'Draft'
      autosave.scheduleAutosave()
      vi.advanceTimersByTime(2000)

      autosave.setServerHash('New', 'New')
      fields.title.value = 'Server'
      autosave.loadDraft()
      expect(autosave.pendingDraft.value).not.toBeNull()

      autosave.discardDraft()

      expect(autosave.pendingDraft.value).toBeNull()
      expect(localStorage.getItem('sakka:draft:v2:tester:blog/tech/post-1')).toBeNull()
    })
  })

  // ── scheduleAutosave + cancelPending ──────────────────────────────

  describe('scheduleAutosave + cancelPending', () => {
    it('persists draft after 2 seconds', () => {
      const fields = makeFields()
      const autosave = useDraftAutosave(fields, { accountId: 'tester' })

      fields.title.value = 'Scheduled'
      autosave.scheduleAutosave()

      // Not yet persisted
      expect(localStorage.getItem('sakka:draft:v2:tester:new')).toBeNull()

      vi.advanceTimersByTime(2000)

      const stored = JSON.parse(localStorage.getItem('sakka:draft:v2:tester:new')!)
      expect(stored.title).toBe('Scheduled')
    })

    it('does not persist if timer has not elapsed', () => {
      const fields = makeFields()
      const autosave = useDraftAutosave(fields, { accountId: 'tester' })

      fields.title.value = 'Not yet'
      autosave.scheduleAutosave()

      vi.advanceTimersByTime(1999)

      expect(localStorage.getItem('sakka:draft:v2:tester:new')).toBeNull()
    })

    it('resets the timer on repeated calls (debounce)', () => {
      const fields = makeFields()
      const autosave = useDraftAutosave(fields, { accountId: 'tester' })

      fields.title.value = 'First'
      autosave.scheduleAutosave()
      vi.advanceTimersByTime(1500)

      fields.title.value = 'Second'
      autosave.scheduleAutosave()
      vi.advanceTimersByTime(1500)

      // Only 3s total elapsed: first timer was cleared at 1.5s,
      // second timer needs 2s from 1.5s mark = fires at 3.5s
      expect(localStorage.getItem('sakka:draft:v2:tester:new')).toBeNull()

      vi.advanceTimersByTime(500)

      const stored = JSON.parse(localStorage.getItem('sakka:draft:v2:tester:new')!)
      expect(stored.title).toBe('Second')
    })

    it('cancelPending prevents the timer from firing', () => {
      const fields = makeFields()
      const autosave = useDraftAutosave(fields, { accountId: 'tester' })

      fields.title.value = 'Cancelled'
      autosave.scheduleAutosave()

      vi.advanceTimersByTime(1000)
      autosave.cancelPending()

      vi.advanceTimersByTime(5000)

      expect(localStorage.getItem('sakka:draft:v2:tester:new')).toBeNull()
    })
  })

  // ── cleanup ───────────────────────────────────────────────────────

  describe('cleanup', () => {
    it('clears the autosave timer', () => {
      const fields = makeFields()
      const autosave = useDraftAutosave(fields, { accountId: 'tester' })

      fields.title.value = 'Cleanup test'
      autosave.scheduleAutosave()

      autosave.cleanup()

      vi.advanceTimersByTime(5000)

      expect(JSON.parse(localStorage.getItem('sakka:draft:v2:tester:new')!).title).toBe('Cleanup test')
    })
  })

  // ── restoreDraft ──────────────────────────────────────────────────

  describe('restoreDraft', () => {
    it('applies pendingDraft fields and clears pendingDraft', () => {
      const fields = makeFields({
        slug: ref('post-1'),
        selectedSpace: ref('blog'),
        selectedCategory: ref('tech'),
        isNew: ref(false),
      })
      const autosave = useDraftAutosave(fields, { accountId: 'tester' })

      // Create a stale-hash scenario to populate pendingDraft
      autosave.setServerHash('Old', 'Old')
      fields.title.value = 'Pending Title'
      fields.body.value = 'Pending Body'
      fields.tags.value = ['pending']
      fields.summary.value = 'Pending Summary'
      fields.draft.value = false

      autosave.scheduleAutosave()
      vi.advanceTimersByTime(2000)

      // Change server hash and reset fields
      autosave.setServerHash('New', 'New')
      fields.title.value = 'Server Title'
      fields.body.value = 'Server Body'
      fields.tags.value = []
      fields.summary.value = ''
      fields.draft.value = true

      autosave.loadDraft()
      expect(autosave.pendingDraft.value).not.toBeNull()

      autosave.restoreDraft()

      expect(fields.title.value).toBe('Pending Title')
      expect(fields.body.value).toBe('Pending Body')
      expect(fields.tags.value).toEqual(['pending'])
      expect(fields.summary.value).toBe('Pending Summary')
      expect(fields.draft.value).toBe(true)
      expect(autosave.pendingDraft.value).toBeNull()
    })

    it('does nothing when pendingDraft is null', () => {
      const fields = makeFields({ title: ref('Unchanged') })
      const autosave = useDraftAutosave(fields, { accountId: 'tester' })

      autosave.restoreDraft()

      expect(fields.title.value).toBe('Unchanged')
      expect(autosave.pendingDraft.value).toBeNull()
    })
  })

  // ── intervalMs option (per-mode autosave cadence) ─────────────────

  describe('intervalMs', () => {
    it('uses the default 2000ms when no intervalMs ref is provided', () => {
      const fields = makeFields()
      const autosave = useDraftAutosave(fields, { accountId: 'tester' })
      fields.title.value = 'Hi'
      autosave.scheduleAutosave()
      vi.advanceTimersByTime(1999)
      expect(localStorage.getItem('sakka:draft:v2:tester:new')).toBeNull()
      vi.advanceTimersByTime(1)
      expect(localStorage.getItem('sakka:draft:v2:tester:new')).not.toBeNull()
    })

    it('fires at 500ms when intervalMs=500 (notes-mode cadence)', () => {
      const fields = makeFields()
      const intervalMs = ref(500)
      const autosave = useDraftAutosave(fields, { intervalMs, accountId: 'tester' })
      fields.title.value = 'Quick'
      autosave.scheduleAutosave()
      vi.advanceTimersByTime(499)
      expect(localStorage.getItem('sakka:draft:v2:tester:new')).toBeNull()
      vi.advanceTimersByTime(1)
      expect(localStorage.getItem('sakka:draft:v2:tester:new')).not.toBeNull()
    })

    it('respects a changed intervalMs on the next schedule call', () => {
      const fields = makeFields()
      const intervalMs = ref(2000)
      const autosave = useDraftAutosave(fields, { intervalMs, accountId: 'tester' })
      fields.title.value = 'First'
      autosave.scheduleAutosave()
      // Caller flips intervalMs (e.g., user navigated to a notes space)
      intervalMs.value = 500
      autosave.scheduleAutosave()  // re-schedule with new interval
      vi.advanceTimersByTime(500)
      expect(localStorage.getItem('sakka:draft:v2:tester:new')).not.toBeNull()
    })
  })
})

describe('draft recovery boundaries', () => {
  beforeEach(() => { vi.stubGlobal('localStorage', createLocalStorageMock()); vi.useFakeTimers() })
  afterEach(() => { vi.useRealTimers(); vi.unstubAllGlobals() })

  it('flushes the latest edits when leaving before debounce', () => {
    const fields = makeFields({ body: ref('last keystroke') })
    const drafts = useDraftAutosave(fields, { accountId: 'alice' })
    drafts.scheduleAutosave()
    drafts.cleanup()
    const reopened = makeFields()
    useDraftAutosave(reopened, { accountId: 'alice' }).loadDraft()
    expect(reopened.body.value).toBe('last keystroke')
  })

  it('never restores another account or an unowned legacy draft', () => {
    const a = useDraftAutosave(makeFields({ body: ref('private Alice text') }), { accountId: 'alice' })
    a.scheduleAutosave(); vi.advanceTimersByTime(2000)
    const b = makeFields()
    useDraftAutosave(b, { accountId: 'bob' }).loadDraft()
    expect(b.body.value).toBe('')
    localStorage.setItem('sakka:draft:new', JSON.stringify({title:'Legacy',body:'unowned',tags:[],summary:'',draft:true,serverHash:'',timestamp:1}))
    const c = makeFields()
    useDraftAutosave(c, { accountId: 'charlie' }).loadDraft()
    expect(c.body.value).toBe('')
  })

  it('recovers publishing and presentation fields along with text', () => {
    const fields = makeFields({visibility:ref('private'), publishAt:ref('2099-01-01'), sticky:ref(true), cover:ref('cover.png'), license:ref('cc0'), date:ref('2026-10-12'), parentCategory:ref('guide'),parentSlug:ref('root'),customSlug:ref('renamed'),slugEditing:ref(true),slugManuallyEdited:ref(true),versionNote:ref('revision')})
    const a = useDraftAutosave(fields, { accountId: 'alice' })
    a.scheduleAutosave(); vi.advanceTimersByTime(2000)
    const fresh = makeFields({visibility:ref('public'),publishAt:ref(null),sticky:ref(false),cover:ref(null),license:ref(null),date:ref(''),parentCategory:ref(null),parentSlug:ref(null),customSlug:ref(''),slugEditing:ref(false),slugManuallyEdited:ref(false),versionNote:ref('')})
    useDraftAutosave(fresh, { accountId: 'alice' }).loadDraft()
    expect(fresh.visibility.value).toBe('private')
    expect(fresh.publishAt.value).toBe('2099-01-01')
    expect(fresh.cover.value).toBe('cover.png')
    expect(fresh.parentSlug.value).toBe('root')
    expect(fresh.customSlug.value).toBe('renamed')
    expect(fresh.versionNote.value).toBe('revision')
  })
})
