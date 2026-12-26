import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest'
import { ref, computed, effectScope } from 'vue'

const replace = vi.hoisted(() => vi.fn())
vi.mock('vue-router', () => ({
  useRouter: () => ({ replace, push: vi.fn() }),
}))
vi.mock('@/composables/useAuth', () => ({ useAuth: () => ({ isAdmin }) }))
vi.mock('@/api/client', () => ({
  createPost: vi.fn((space: string, category: string, data: UpdatePost) => server.update(space, category, 'test-slug', { ...data, slug: 'test-slug' })),
  updatePost: vi.fn((...request: Parameters<PostServer['update']>) => server.update(...request)),
  getPost: vi.fn(() => server.get()),
  deletePost: vi.fn().mockResolvedValue(undefined),
}))

import { useEditorSave } from './useEditorSave'
import { createPost, updatePost, deletePost, getPost } from '@/api/client'
import { HttpError } from '@/api/http-error'
import type { UpdatePost } from '@/api/types'
import { useFormSnapshot } from './useFormSnapshot'
import { readEditorForm } from '@/editor/editor-form'
import { postServer, type PostServer } from '@/utils/post-server-test-fixtures'

const isAdmin = ref(true)
let server = postServer({ slug: 'test-slug' })
beforeEach(() => { server = postServer({ slug: 'test-slug' }) })

type UseEditorSaveOptions = Parameters<typeof useEditorSave>[0]

function makeOpts(overrides: Partial<UseEditorSaveOptions> = {}): UseEditorSaveOptions {
  return {
    title: ref('Test Post'),
    summary: ref(''), byline: ref(''),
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
    blockedTime: ref(null),
    limitedEditing: ref(false),
    stored: ref(null),
    unconfirmed: ref([]),
    savesItself: () => false,
    error: ref(''),
    isDirty: ref(false),
    takeSnapshot: vi.fn(), snapshotState: vi.fn(),
    resetBaseline: vi.fn(),
    draftAutosave: {
      persistDraft: vi.fn().mockReturnValue(true),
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

  describe('missingReason', () => {
    it('is null for a complete form', () => {
      const editor = useEditorSave(makeOpts())
      expect(editor.missingReason.value).toBeNull()
      expect(editor.canSave.value).toBe(true)
    })

    it('names the first missing thing: title, space, category, slug, then publication date', () => {
      const slug = ref('')
      const opts = makeOpts({
        title: ref('  '), selectedSpace: ref(''), selectedCategory: ref(''),
        effectiveSlug: computed(() => slug.value), date: ref('not a date'),
      })
      const editor = useEditorSave(opts)
      const seen: Array<string | null> = [editor.missingReason.value]
      opts.title.value = 'Title'; seen.push(editor.missingReason.value)
      opts.selectedSpace.value = 'blog'; seen.push(editor.missingReason.value)
      opts.selectedCategory.value = 'general'; seen.push(editor.missingReason.value)
      slug.value = 'a-slug'; seen.push(editor.missingReason.value)
      expect(seen).toEqual(['title', 'space', 'category', 'slug', 'date'])
      expect(editor.canSave.value).toBe(false)
    })

    it('reports an invalid publication date once the rest is complete, and ignores loading and saving', () => {
      const loaded = ref(false)
      const editor = useEditorSave(makeOpts({ loaded, date: ref('not a date') }))
      expect(editor.missingReason.value).toBe('date')
      expect(editor.canSave.value).toBe(false)
      const complete = useEditorSave(makeOpts({ loaded: ref(false) }))
      expect(complete.missingReason.value).toBeNull()
      expect(complete.canSave.value).toBe(false)
    })
  })

  it('ends the blocked schedule only with a save that sends another time', async () => {
    const time = '2026-12-26T09:00:00Z'
    server = postServer({ slug: 'test-slug', publish_at: time, schedule_blocked: true })
    const blockedTime = ref<string | null>(time), publishAt = ref<string | null>(time)
    const editor = useEditorSave(makeOpts({ slug: ref('test-slug'), isEditing: computed(() => true), blockedTime, publishAt }))
    await editor.updatePublished()
    expect(blockedTime.value).toBe(time)
    publishAt.value = '2027-01-01T09:00:00Z'
    vi.mocked(updatePost).mockRejectedValueOnce(new Error('offline'))
    await editor.schedule()
    expect(blockedTime.value).toBe(time)
    await editor.schedule()
    expect(blockedTime.value).toBeNull()
  })

  describe('a post with a blocked schedule', () => {
    const time = '2026-12-26T09:00:00Z', newTime = '2100-01-01T09:00:00Z'
    const missing = new HttpError('Post not found', 404)
    function open(isDraft: boolean) {
      server = postServer({ slug: 'test-slug', draft: isDraft, publish_at: time, schedule_blocked: true })
      const opts = makeOpts({
        slug: ref('test-slug'), isEditing: computed(() => true),
        draft: ref(isDraft), blockedTime: ref<string | null>(time), publishAt: ref<string | null>(time),
      })
      return { opts, editor: useEditorSave(opts) }
    }

    it('goes back to the list, which says Saved, when the new time hides the post', async () => {
      vi.mocked(getPost).mockRejectedValueOnce(missing)
      const { opts, editor } = open(false)
      opts.publishAt.value = newTime
      await editor.updatePublished()
      expect(updatePost).toHaveBeenCalledExactlyOnceWith('blog', 'general', 'test-slug', expect.objectContaining({ publish_at: newTime }))
      expect(replace.mock.calls).toEqual([[{ path: '/s/blog/posts', state: { saved: true } }]])
      expect(opts.reloadHistory).not.toHaveBeenCalled()
      expect([opts.error.value, editor.saveState.value]).toEqual(['', 'saved'])
    })

    it('stays on a post that is still there, or whose state is unknown', async () => {
      for (const answer of [async () => ({} as never), async () => { throw new HttpError('Server error', 500) }]) {
        vi.mocked(getPost).mockImplementationOnce(answer)
        const { opts, editor } = open(false)
        await editor.publish()
        expect(updatePost).toHaveBeenLastCalledWith('blog', 'general', 'test-slug', expect.objectContaining({ draft: false, publish_at: '' }))
        expect(opts.reloadHistory).toHaveBeenCalledOnce()
      }
      expect(getPost).toHaveBeenCalledTimes(2)
      expect(replace).not.toHaveBeenCalled()
    })

    it('stays where the writer went while the post was read again', async () => {
      let answer!: (reason: Error) => void
      vi.mocked(getPost).mockReturnValueOnce(new Promise((_, reject) => { answer = reject }))
      const { opts, editor } = open(false)
      opts.publishAt.value = newTime
      const saving = editor.updatePublished()
      await vi.waitFor(() => expect(getPost).toHaveBeenCalledOnce())
      const leaving = editor.prepareToLeave()
      answer(missing)
      await Promise.all([saving, leaving])
      expect(replace).not.toHaveBeenCalled()
    })

    it('takes no input while the save that ends the block runs', async () => {
      const seen: boolean[] = []
      const { opts, editor } = open(false)
      opts.limitedEditing.value = true
      const look = <T extends unknown[], R>(answer: (...request: T) => Promise<R>) => (...request: T) => { seen.push(editor.endingBlock.value); return answer(...request) }
      vi.mocked(updatePost).mockImplementationOnce(look((...request) => server.update(...request))).mockImplementationOnce(look((...request) => server.update(...request)))
        .mockImplementationOnce(async () => { seen.push(editor.endingBlock.value); throw new Error('offline') })
      vi.mocked(getPost).mockImplementationOnce(look(() => server.get()))
      await editor.updatePublished()
      expect(seen).toEqual([false])
      opts.publishAt.value = newTime
      await editor.updatePublished()
      expect([seen, editor.endingBlock.value]).toEqual([[false, true, true], false])
      opts.blockedTime.value = time
      opts.limitedEditing.value = true
      await editor.updatePublished()
      expect([seen, editor.endingBlock.value]).toEqual([[false, true, true, true], false])
    })

    it('takes input from the author while the block ends', async () => {
      const { opts, editor } = open(false)
      opts.publishAt.value = newTime
      const saving = editor.updatePublished()
      expect([editor.saving.value, editor.endingBlock.value]).toEqual([true, false])
      await saving
      expect(opts.blockedTime.value).toBeNull()
    })

    it('takes input from an administrator while the post is published, which leaves it open to them', async () => {
      for (const entered of [null, '2026-10-01T09:00:00.000Z']) {
        const { opts, editor } = open(false)
        opts.limitedEditing.value = true
        opts.publishAt.value = entered
        const saving = entered ? editor.updatePublished() : editor.publish()
        expect([editor.saving.value, editor.endingBlock.value]).toEqual([true, false])
        await saving
        expect(opts.blockedTime.value).toBeNull()
      }
    })

    it('takes input again when the way back to the list fails', async () => {
      vi.mocked(getPost).mockRejectedValueOnce(missing)
      replace.mockRejectedValueOnce(new Error('page not loaded'))
      const { opts, editor } = open(false)
      opts.limitedEditing.value = true
      opts.publishAt.value = newTime
      await expect(editor.updatePublished()).rejects.toThrow('page not loaded')
      expect(editor.endingBlock.value).toBe(false)
    })

    it('lets the whole post be changed only once the block has ended', async () => {
      const { opts, editor } = open(false)
      opts.limitedEditing.value = true
      await editor.updatePublished()
      expect(opts.limitedEditing.value).toBe(true)
      await editor.publish()
      expect(opts.limitedEditing.value).toBe(false)
    })

    it('keeps the time of a draft whose text is saved', async () => {
      const { opts, editor } = open(true)
      await editor.saveDraft()
      expect(updatePost).toHaveBeenLastCalledWith('blog', 'general', 'test-slug', expect.objectContaining({ draft: true, publish_at: time }))
      expect([opts.publishAt.value, opts.blockedTime.value]).toEqual([time, time])
      expect(getPost).not.toHaveBeenCalled()
    })

    it.each([
      ['an earlier time', '2026-10-01T09:00:00.000Z'], ['a half-typed year', '0020-01-01T09:00:00.000Z'],
      ['the same time in other text', '2026-12-26T09:00:00.000Z'], ['no time that can be read', 'soon'],
    ])('saves only the text of a blocked draft with %s', async (_, entered) => {
      const { opts, editor } = open(true)
      opts.publishAt.value = entered
      await editor.saveDraft()
      expect(updatePost).toHaveBeenLastCalledWith('blog', 'general', 'test-slug', expect.objectContaining({ draft: true, publish_at: time }))
      expect([opts.draft.value, opts.publishAt.value, opts.blockedTime.value]).toEqual([true, time, time])
      expect(getPost).not.toHaveBeenCalled()
    })

    it('keeps the stored text of the same time when the post is not a draft', async () => {
      const { opts, editor } = open(false)
      opts.publishAt.value = '2026-12-26T09:00:00.000Z'
      await editor.updatePublished()
      expect(updatePost).toHaveBeenLastCalledWith('blog', 'general', 'test-slug', expect.objectContaining({ draft: false, publish_at: time }))
      expect([opts.publishAt.value, opts.blockedTime.value]).toEqual([time, time])
    })

    it('drops a new time when a blog post is saved as a draft', async () => {
      const { opts, editor } = open(true)
      opts.publishAt.value = newTime
      await editor.saveDraft()
      expect(updatePost).toHaveBeenLastCalledWith('blog', 'general', 'test-slug', expect.objectContaining({ draft: true, publish_at: '' }))
    })

    it.each([
      ['an article without a time', true, null], ['an article with a new time', true, newTime], ['an article that was no draft', false, time],
    ])('keeps the blocked time when an administrator saves %s as a draft', async (_, isDraft, entered) => {
      const { opts, editor } = open(isDraft)
      opts.limitedEditing.value = true
      opts.publishAt.value = entered
      await editor.saveDraft()
      expect(updatePost).toHaveBeenCalledExactlyOnceWith('blog', 'general', 'test-slug', expect.objectContaining({ draft: true, publish_at: time }))
      expect([opts.draft.value, opts.publishAt.value, opts.blockedTime.value, opts.limitedEditing.value]).toEqual([true, time, time, true])
      expect(getPost).not.toHaveBeenCalled()
    })

    it('changes nothing about a blocked article whose time an administrator removes', async () => {
      const { opts, editor } = open(false)
      opts.limitedEditing.value = true
      opts.publishAt.value = null
      await editor.updatePublished()
      expect(updatePost).toHaveBeenCalledExactlyOnceWith('blog', 'general', 'test-slug', expect.objectContaining({ draft: false, publish_at: time }))
      expect([opts.draft.value, opts.publishAt.value, opts.blockedTime.value]).toEqual([false, time, time])
    })

    it('lets the author take the time from a blocked draft', async () => {
      const { opts, editor } = open(true)
      opts.publishAt.value = null
      await editor.saveDraft()
      expect(updatePost).toHaveBeenLastCalledWith('blog', 'general', 'test-slug', expect.objectContaining({ draft: true, publish_at: '' }))
      expect(opts.blockedTime.value).toBeNull()
    })

    it('drops the time of a post that is made a draft', async () => {
      const { opts, editor } = open(false)
      await editor.saveDraft()
      expect(updatePost).toHaveBeenLastCalledWith('blog', 'general', 'test-slug', expect.objectContaining({ draft: true, publish_at: '' }))
      expect(opts.blockedTime.value).toBeNull()
    })
  })

  it('waits for the note autosave before sending a confirmed rename', async () => {
    const opts = makeOpts({ slug: ref('test-slug'), isEditing: computed(() => true) })
    const editor = useEditorSave(opts)
    const saving = editor.saveDraft()
    const renaming = editor.renameSlug('new-slug')
    expect(updatePost).toHaveBeenCalledOnce()
    await Promise.all([saving, renaming])

    expect(updatePost).toHaveBeenCalledTimes(2)
    expect(updatePost).toHaveBeenLastCalledWith('blog', 'general', 'test-slug',
      expect.objectContaining({ slug: 'new-slug' }))
  })

  it('drops a pending rename when the writer leaves during autosave', async () => {
    const opts = makeOpts({ slug: ref('test-slug'), isEditing: computed(() => true) })
    const editor = useEditorSave(opts)
    await Promise.all([editor.saveDraft(), editor.renameSlug('new-slug'), editor.prepareToLeave()])
    expect(updatePost).toHaveBeenCalledOnce()
    expect(opts.slug.value).toBe('test-slug')
  })

  it('does not send a pending rename to a different space with the same slug', async () => {
    const opts = makeOpts({ slug: ref('test-slug'), isEditing: computed(() => true) })
    const editor = useEditorSave(opts)
    const saving = editor.saveDraft()
    const renaming = editor.renameSlug('new-slug')
    opts.selectedSpace.value = 'other'
    await Promise.all([saving, renaming])
    expect(updatePost).toHaveBeenCalledOnce()
  })

  it('does not retry a refused note rename when saving the next edit', async () => {
    const opts = makeOpts({ slug: ref('test-slug'), isEditing: computed(() => true) })
    const editor = useEditorSave(opts)
    vi.mocked(updatePost).mockRejectedValueOnce(new HttpError('Address in use', 409))

    await editor.renameSlug('taken')
    expect(updatePost).toHaveBeenCalledWith('blog', 'general', 'test-slug',
      expect.objectContaining({ slug: 'taken', draft: true }))
    expect(opts.error.value).toBe('Address in use')
    expect(opts.slug.value).toBe('test-slug')

    opts.body.value = 'another edit'
    await editor.saveDraft()
    expect(updatePost).toHaveBeenCalledTimes(2)
    expect(updatePost).toHaveBeenLastCalledWith('blog', 'general', 'test-slug',
      expect.objectContaining({ slug: undefined, body: 'another edit', draft: true }))
  })

  it('says what is missing when a rename cannot be saved', async () => {
    const title = ref(' '), date = ref('2026-01-01')
    const opts = makeOpts({ slug: ref('test-slug'), isEditing: computed(() => true), title, date })
    const editor = useEditorSave(opts)
    await editor.renameSlug('new-slug')
    expect(opts.error.value).toBe('No title')
    title.value = 'Title'; date.value = 'not a date'
    await editor.renameSlug('new-slug')
    expect(opts.error.value).toBe('Publication date is not valid')
    expect(updatePost).not.toHaveBeenCalled()
    date.value = '2026-01-01'
    await editor.renameSlug('new-slug')
    expect(opts.error.value).toBe('')
    expect(updatePost).toHaveBeenCalledOnce()
  })

  describe('delete', () => {
    const confirm = vi.fn()
    beforeEach(() => { confirm.mockReturnValue(true); vi.stubGlobal('confirm', confirm) })
    afterEach(() => { vi.unstubAllGlobals() })

    function autosaving() {
      let finish!: () => void
      vi.mocked(updatePost).mockImplementationOnce(() => new Promise(resolve => {
        finish = () => resolve({ slug: 'test-slug', title: 'Test Post', date: '2026-01-01', tags: [], draft: true, content_type: 'typst', visibility: 'public', sticky: false })
      }))
      const opts = makeOpts({ slug: ref('test-slug'), isEditing: computed(() => true) })
      const editor = useEditorSave(opts)
      return { opts, editor, saved: editor.saveDraft(), finish }
    }

    it('waits for a running autosave, then asks and deletes', async () => {
      const { editor, saved, finish } = autosaving()
      const deleting = editor.handleDelete()
      await Promise.resolve()
      expect(confirm).not.toHaveBeenCalled()
      expect(deletePost).not.toHaveBeenCalled()
      finish()
      await Promise.all([saved, deleting])
      expect(confirm).toHaveBeenCalledOnce()
      expect(deletePost).toHaveBeenCalledExactlyOnceWith('blog', 'general', 'test-slug')
    })

    it.each([
      { admin: true, question: "Move 'Test Post' to trash? You can restore it later." },
      { admin: false, question: "Move 'Test Post' to trash? An admin can restore it." },
    ])('asks in the words of the Posts page (admin: $admin)', async ({ admin, question }) => {
      isAdmin.value = admin
      confirm.mockReturnValue(false)
      await useEditorSave(makeOpts({ slug: ref('test-slug'), isEditing: computed(() => true) })).handleDelete()
      expect(confirm).toHaveBeenCalledExactlyOnceWith(question)
      expect(deletePost).not.toHaveBeenCalled()
    })

    it('does not ask about another document opened during the autosave', async () => {
      const { opts, editor, saved, finish } = autosaving()
      const deleting = editor.handleDelete()
      opts.slug.value = 'other-post'
      finish()
      await Promise.all([saved, deleting])
      expect(confirm).not.toHaveBeenCalled()
      expect(deletePost).not.toHaveBeenCalled()
    })
  })

  describe('duplicate', () => {
    it('creates a separate private draft from current fields without changing the source', async () => {
      const opts = makeOpts({
        title: ref('Original'), body: ref('unsaved edits'), tags: ref(['work']),
        summary: ref('Summary'), byline: ref('Aya'), slug: ref('original'),
        isEditing: computed(() => true), draft: ref(false),
        visibility: ref('public'), publishAt: ref('2026-12-01T12:00:00Z'),
      })
      const before = readEditorForm(opts)
      const editor = useEditorSave(opts)

      await editor.duplicate()

      expect(createPost).toHaveBeenCalledOnce()
      expect(createPost).toHaveBeenCalledWith('blog', 'general', expect.objectContaining({
        title: 'Original (copy)', body: 'unsaved edits', tags: ['work'],
        summary: 'Summary', byline: 'Aya', draft: true, visibility: 'private',
      }))
      const created = vi.mocked(createPost).mock.calls[0]![2]
      expect(created.slug).toMatch(/^original-copy-[a-z0-9]+$/)
      expect(created).not.toHaveProperty('publish_at')
      expect(updatePost).not.toHaveBeenCalled()
      expect(readEditorForm(opts)).toEqual(before)
      expect(opts.slug.value).toBe('original')
    })

    it('reports create errors and leaves the original editable', async () => {
      vi.mocked(createPost).mockRejectedValueOnce(new Error('Network unavailable'))
      const opts = makeOpts({ slug: ref('original'), isEditing: computed(() => true) })
      const editor = useEditorSave(opts)

      await editor.duplicate()

      expect(opts.error.value).toContain('Network unavailable')
      expect(editor.saving.value).toBe(false)
      expect(opts.slug.value).toBe('original')
      expect(editor.canSave.value).toBe(true)
    })
  })

  describe('save feedback', () => {
    it('distinguishes loading, saved documents, unsaved changes and new documents', () => {
      const loaded = ref(false)
      const editing = ref(true)
      const opts = makeOpts({ loaded, isEditing: computed(() => editing.value) })
      const editor = useEditorSave(opts)
      expect(editor.saveState.value).toBe('loading')
      loaded.value = true
      expect(editor.saveState.value).toBe('saved')
      opts.isDirty.value = true
      expect(editor.saveState.value).toBe('dirty')
      opts.isDirty.value = false
      editing.value = false
      expect(editor.saveState.value).toBe('dirty')
    })

    it('does not label unrelated editor errors as failed saves', () => {
      const opts = makeOpts({ error: ref('Preview unavailable'), isEditing: computed(() => true) })
      expect(useEditorSave(opts).saveState.value).toBe('saved')
    })

    it('reports a failed request and clears the failure through a successful retry', async () => {
      let rejectFirst!: (error: Error) => void
      vi.mocked(updatePost).mockImplementationOnce(() => new Promise((_, reject) => { rejectFirst = reject }))
      const opts = makeOpts({ slug: ref('test-slug'), isEditing: computed(() => true) })
      const editor = useEditorSave(opts)
      const first = editor.updatePublished()
      expect(editor.saveState.value).toBe('saving')
      rejectFirst(new Error('Network unavailable'))
      await first
      expect(editor.saveState.value).toBe('error')
      const retry = editor.updatePublished()
      expect(editor.saveState.value).toBe('saving')
      await retry
      expect(editor.saveState.value).toBe('saved')
    })
  })

  // ── canSave ───────────────────────────────────────────────────────

  describe('canSave', () => {
    it('blocks an incomplete publication date and sends the exact valid timestamp on create', async () => {
      const opts = makeOpts({ date: ref('T10:00:53') })
      const editor = useEditorSave(opts)
      expect(editor.canSave.value).toBe(false)
      await editor.saveDraft()
      expect(createPost).not.toHaveBeenCalled()
      opts.date.value = '2026-10-09T07:00:53.123+09:00'
      await editor.saveDraft()
      expect(createPost).toHaveBeenCalledWith('blog', 'general', expect.objectContaining({ date: opts.date.value }))
    })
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
      const { canSave, saving, updatePublished } = useEditorSave(opts)
      vi.mocked(createPost).mockReturnValueOnce(new Promise(() => {}))
      updatePublished()
      expect([saving.value, canSave.value]).toEqual([true, false])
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
    it('sets draft=true and publishAt=null after saving', async () => {
      const draft = ref(false)
      const publishAt = ref<string | null>('2099-01-01T00:00:00Z')
      const opts = makeOpts({ draft, publishAt })
      const { saveDraft } = useEditorSave(opts)

      await saveDraft()

      expect(draft.value).toBe(true)
      expect(publishAt.value).toBeNull()
    })
  })

  // ── publish ───────────────────────────────────────────────────────

  describe('publish', () => {
    it('sets draft=false and publishAt=null after saving', async () => {
      const draft = ref(true)
      const publishAt = ref<string | null>('2099-01-01T00:00:00Z')
      const opts = makeOpts({ draft, publishAt })
      const { publish } = useEditorSave(opts)

      await publish()

      expect(draft.value).toBe(false)
      expect(publishAt.value).toBeNull()
    })
  })

  // ── schedule ──────────────────────────────────────────────────────

  describe('schedule', () => {
    it('sets draft=false and preserves publishAt', async () => {
      const scheduledDate = '2099-06-15T12:00:00Z'
      const draft = ref(true)
      const publishAt = ref<string | null>(scheduledDate)
      const opts = makeOpts({ draft, publishAt })
      const { schedule } = useEditorSave(opts)

      await schedule()

      expect(draft.value).toBe(false)
      expect(publishAt.value).toBe(scheduledDate)
    })
  })
})

describe('save acknowledgements', () => {
  it('keeps edits made during an update dirty and recoverable', async () => {
    let finish!: (value: Awaited<ReturnType<typeof updatePost>>) => void
    vi.mocked(updatePost).mockImplementationOnce(() => new Promise(resolve => { finish = resolve }))
    const opts = makeOpts({ slug: ref('test-slug'), isEditing: computed(() => true) })
    const form = useFormSnapshot(() => Object.values(readEditorForm(opts)))
    form.takeSnapshot()
    opts.body.value = 'submitted text'
    opts.takeSnapshot = saved => form.takeSnapshot(Object.values(saved))
    opts.isDirty = form.isDirty
    const save = useEditorSave(opts)
    const pending = save.updatePublished()
    opts.body.value = 'typed while saving'
    opts.tags.value.push('new tag')
    finish({ slug: 'test-slug', title:'Test Post', date:'2026-01-01', tags:[], draft:true, content_type:'typst', visibility:'public', sticky:false })
    await pending
    await Promise.resolve()
    expect(opts.body.value).toBe('typed while saving')
    expect(form.isDirty.value).toBe(true)
    expect(opts.draftAutosave.clearDraft).not.toHaveBeenCalled()
    expect(opts.draftAutosave.setServerHash).toHaveBeenCalledWith('Test Post', 'submitted text', expect.objectContaining({ body: 'submitted text', tags: [] }))
    expect(opts.resetBaseline).toHaveBeenCalledWith('submitted text')
  })

  it('does not leave a failed publish marked published', async () => {
    vi.mocked(updatePost).mockRejectedValueOnce(new Error('offline'))
    const opts = makeOpts({ slug: ref('test-slug'), isEditing: computed(() => true) })
    const save = useEditorSave(opts)
    await save.publish()
    await Promise.resolve()
    expect(opts.draft.value).toBe(true)
    expect(opts.error.value).toBe('offline')
    expect(opts.draftAutosave.clearDraft).not.toHaveBeenCalled()
  })
})

it('ignores a save completion after its document has been disposed', async () => {
  let finish!: (value: Awaited<ReturnType<typeof updatePost>>) => void
  vi.mocked(updatePost).mockImplementationOnce(() => new Promise(resolve => { finish=resolve }))
  const opts=makeOpts({slug:ref('test-slug'),isEditing:computed(()=>true)})
  const scope=effectScope(), save=scope.run(()=>useEditorSave(opts))!
  const pending=save.updatePublished()
  scope.stop()
  opts.body.value='another document'
  finish({slug:'test-slug',title:'Test Post',date:'2026-01-01',tags:[],draft:true,content_type:'typst',visibility:'public',sticky:false})
  await pending
  expect(opts.takeSnapshot).not.toHaveBeenCalled()
  expect(opts.draftAutosave.clearDraft).not.toHaveBeenCalled()
  expect(opts.body.value).toBe('another document')
})

it('sends explicit clears for removed summary, license and cover', async () => {
  vi.mocked(updatePost).mockClear()
  const opts=makeOpts({slug:ref('test-slug'),isEditing:computed(()=>true)})
  await useEditorSave(opts).updatePublished()
  expect(updatePost).toHaveBeenCalledWith('blog','general','test-slug',expect.objectContaining({summary:'',license:'',cover:''}))
})


it('waits for a create before leaving and preserves later edits under its returned slug', async () => {
  let finish!: (value: Awaited<ReturnType<typeof createPost>>) => void
  vi.mocked(createPost).mockImplementationOnce(() => new Promise(resolve => { finish = resolve }))
  const opts = makeOpts()
  const form = useFormSnapshot(() => Object.values(readEditorForm(opts)))
  form.takeSnapshot()
  opts.takeSnapshot = saved => form.takeSnapshot(Object.values(saved))
  opts.isDirty = form.isDirty
  opts.draftAutosave.draftKey = () => opts.slug.value || 'new'
  const keys: string[] = []
  opts.draftAutosave.persistDraft = () => { keys.push(opts.slug.value || 'new'); return true }
  const save = useEditorSave(opts)
  const pending = save.saveDraft()
  opts.body.value = 'typed while creating'
  let left = false
  const leaving = save.prepareToLeave().then(() => { left = true })
  await Promise.resolve()
  expect(left).toBe(false)
  finish({slug:'created-post',title:'Test Post',date:'2026-01-01',tags:[],draft:true,content_type:'typst',visibility:'public',sticky:false})
  await Promise.all([pending, leaving])
  expect(opts.slug.value).toBe('created-post')
  expect(form.isDirty.value).toBe(true)
  expect(keys).toEqual(['new','created-post'])
  expect(opts.draftAutosave.clearDraft).toHaveBeenCalledWith('new')
})

it('cannot save metadata before the server document is loaded', () => {
  const loaded = ref(false)
  const save = useEditorSave(makeOpts({loaded}))
  expect(save.canSave.value).toBe(false)
  loaded.value = true
  expect(save.canSave.value).toBe(true)
})

it('saves and explicitly clears the public byline', async () => {
  const opts = makeOpts({ isEditing: computed(() => true), slug: ref('test-slug'), byline: ref('Aya') })
  const editor = useEditorSave(opts)
  await editor.updatePublished()
  expect(updatePost).toHaveBeenLastCalledWith('blog', 'general', 'test-slug', expect.objectContaining({ byline: 'Aya' }))
  opts.byline.value = ''
  await editor.updatePublished()
  expect(updatePost).toHaveBeenLastCalledWith('blog', 'general', 'test-slug', expect.objectContaining({ byline: '' }))
})
