import { describe, it, expect, vi, beforeEach } from 'vitest'
import { ref, computed, type Ref, type ComputedRef } from 'vue'

vi.mock('vue-router', () => ({
  useRouter: () => ({ replace: vi.fn(), push: vi.fn() }),
}))
vi.mock('@/api/client', () => ({
  createPost: vi.fn().mockResolvedValue({ slug: 'test-slug' }),
  updatePost: vi.fn().mockResolvedValue({ slug: 'test-slug' }),
  deletePost: vi.fn().mockResolvedValue(undefined),
}))

import { useEditorSave } from './useEditorSave'

interface UseEditorSaveOptions {
  title: Ref<string>
  summary: Ref<string>
  tags: Ref<string[]>
  body: Ref<string>
  draft: Ref<boolean>
  date: Ref<string>
  versionNote: Ref<string>
  publishAt: Ref<string | null>
  visibility: Ref<string>
  sticky: Ref<boolean>
  parentCategory: Ref<string | null>
  parentSlug: Ref<string | null>
  license: Ref<string | null>
  cover: Ref<string | null>
  slug: Ref<string>
  customSlug: Ref<string>
  slugEditing: Ref<boolean>
  slugManuallyEdited: Ref<boolean>
  selectedSpace: Ref<string>
  selectedCategory: Ref<string>
  effectiveSlug: ComputedRef<string>
  isEditing: ComputedRef<boolean>
  postStatus: ComputedRef<string>
  error: Ref<string>
  takeSnapshot: () => void
  resetBaseline: () => void
  draftAutosave: {
    cancelPending: () => void
    draftKey: () => string
    setServerHash: (t: string, b: string) => void
    clearDraft: () => void
  }
  reloadHistory: () => void
}

function makeOpts(overrides: Partial<UseEditorSaveOptions> = {}): UseEditorSaveOptions {
  return {
    title: ref('Test Post'),
    summary: ref(''),
    tags: ref([]),
    body: ref('content'),
    draft: ref(true),
    date: ref('2026-01-01'),
    versionNote: ref(''),
    publishAt: ref(null),
    visibility: ref('public'),
    sticky: ref(false),
    parentCategory: ref(null),
    parentSlug: ref(null),
    license: ref(null),
    cover: ref(null),
    slug: ref(''),
    customSlug: ref(''),
    slugEditing: ref(false),
    slugManuallyEdited: ref(false),
    selectedSpace: ref('blog'),
    selectedCategory: ref('general'),
    effectiveSlug: computed(() => 'test-slug'),
    isEditing: computed(() => false),
    postStatus: computed(() => 'draft'),
    error: ref(''),
    takeSnapshot: vi.fn(),
    resetBaseline: vi.fn(),
    draftAutosave: {
      cancelPending: vi.fn(),
      draftKey: () => 'key',
      setServerHash: vi.fn(),
      clearDraft: vi.fn(),
    },
    reloadHistory: vi.fn(),
    ...overrides,
  }
}

describe('useEditorSave', () => {
  beforeEach(() => {
    vi.clearAllMocks()
  })

  // ── canSave ───────────────────────────────────────────────────────

  describe('canSave', () => {
    it('returns true when all required fields are filled', () => {
      const opts = makeOpts()
      const { canSave } = useEditorSave(opts)
      expect(canSave.value).toBe(true)
    })

    it('returns false when title is empty', () => {
      const opts = makeOpts({ title: ref('') })
      const { canSave } = useEditorSave(opts)
      expect(canSave.value).toBe(false)
    })

    it('returns false when title is whitespace-only', () => {
      const opts = makeOpts({ title: ref('   ') })
      const { canSave } = useEditorSave(opts)
      expect(canSave.value).toBe(false)
    })

    it('returns false when selectedSpace is empty', () => {
      const opts = makeOpts({ selectedSpace: ref('') })
      const { canSave } = useEditorSave(opts)
      expect(canSave.value).toBe(false)
    })

    it('returns false when selectedCategory is empty', () => {
      const opts = makeOpts({ selectedCategory: ref('') })
      const { canSave } = useEditorSave(opts)
      expect(canSave.value).toBe(false)
    })

    it('returns false when effectiveSlug is empty', () => {
      const opts = makeOpts({ effectiveSlug: computed(() => '') })
      const { canSave } = useEditorSave(opts)
      expect(canSave.value).toBe(false)
    })

    it('returns false while saving is in progress', () => {
      const opts = makeOpts()
      const { canSave, saving } = useEditorSave(opts)
      saving.value = true
      expect(canSave.value).toBe(false)
    })
  })

  // ── hasScheduledDate ──────────────────────────────────────────────

  describe('hasScheduledDate', () => {
    it('returns false when publishAt is null', () => {
      const opts = makeOpts({ publishAt: ref(null) })
      const { hasScheduledDate } = useEditorSave(opts)
      expect(hasScheduledDate.value).toBe(false)
    })

    it('returns true for a future date', () => {
      const future = new Date(Date.now() + 86_400_000).toISOString()
      const opts = makeOpts({ publishAt: ref(future) })
      const { hasScheduledDate } = useEditorSave(opts)
      expect(hasScheduledDate.value).toBe(true)
    })

    it('returns false for a past date', () => {
      const past = new Date(Date.now() - 86_400_000).toISOString()
      const opts = makeOpts({ publishAt: ref(past) })
      const { hasScheduledDate } = useEditorSave(opts)
      expect(hasScheduledDate.value).toBe(false)
    })

    it('returns false for an invalid date string', () => {
      const opts = makeOpts({ publishAt: ref('not-a-date') })
      const { hasScheduledDate } = useEditorSave(opts)
      expect(hasScheduledDate.value).toBe(false)
    })
  })

  // ── saveDraft ─────────────────────────────────────────────────────

  describe('saveDraft', () => {
    it('sets draft=true and publishAt=null before saving', () => {
      const draft = ref(false)
      const publishAt = ref<string | null>('2099-01-01T00:00:00Z')
      const opts = makeOpts({ draft, publishAt })
      const { saveDraft } = useEditorSave(opts)

      saveDraft()

      expect(draft.value).toBe(true)
      expect(publishAt.value).toBeNull()
    })
  })

  // ── publish ───────────────────────────────────────────────────────

  describe('publish', () => {
    it('sets draft=false and publishAt=null before saving', () => {
      const draft = ref(true)
      const publishAt = ref<string | null>('2099-01-01T00:00:00Z')
      const opts = makeOpts({ draft, publishAt })
      const { publish } = useEditorSave(opts)

      publish()

      expect(draft.value).toBe(false)
      expect(publishAt.value).toBeNull()
    })
  })

  // ── schedule ──────────────────────────────────────────────────────

  describe('schedule', () => {
    it('sets draft=false and preserves publishAt', () => {
      const scheduledDate = '2099-06-15T12:00:00Z'
      const draft = ref(true)
      const publishAt = ref<string | null>(scheduledDate)
      const opts = makeOpts({ draft, publishAt })
      const { schedule } = useEditorSave(opts)

      schedule()

      expect(draft.value).toBe(false)
      expect(publishAt.value).toBe(scheduledDate)
    })
  })
})
