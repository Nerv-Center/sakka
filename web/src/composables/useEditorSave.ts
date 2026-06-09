import { ref, computed, type Ref, type ComputedRef } from 'vue'
import { useRouter } from 'vue-router'
import { createPost, updatePost, deletePost } from '@/api/client'
import { toErrorMessage } from '@/utils/error'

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
  /** Take a form snapshot after save */
  takeSnapshot: () => void
  /** Reset diff baseline after save */
  resetBaseline: () => void
  /** Draft autosave integration */
  draftAutosave: {
    cancelPending: () => void
    draftKey: () => string
    setServerHash: (title: string, body: string) => void
    clearDraft: () => void
  }
  /** Reload history panel if open */
  reloadHistory: () => void
}

export function useEditorSave(opts: UseEditorSaveOptions) {
  const router = useRouter()
  const saving = ref(false)
  const saveStatus = ref<'idle' | 'saved'>('idle')
  const lastSavedAt = ref<number | null>(null)

  const canSave = computed(() =>
    opts.title.value.trim() !== '' &&
    opts.selectedSpace.value !== '' &&
    opts.selectedCategory.value !== '' &&
    opts.effectiveSlug.value !== '' &&
    !saving.value
  )

  const hasScheduledDate = computed(() => {
    if (!opts.publishAt.value) return false
    const dt = new Date(opts.publishAt.value)
    return !isNaN(dt.getTime()) && dt > new Date()
  })

  async function doSave() {
    if (!canSave.value) return
    opts.draftAutosave.cancelPending()

    saving.value = true
    opts.error.value = ''

    try {
      if (opts.isEditing.value) {
        const slugPayload = opts.slugEditing.value && opts.customSlug.value !== opts.slug.value
          ? opts.customSlug.value : undefined
        const oldDraftKey = opts.draftAutosave.draftKey()
        const result = await updatePost(opts.selectedSpace.value, opts.selectedCategory.value, opts.slug.value, {
          title: opts.title.value,
          slug: slugPayload,
          tags: opts.tags.value,
          summary: opts.summary.value || undefined,
          draft: opts.draft.value,
          body: opts.body.value,
          note: opts.versionNote.value || undefined,
          date: opts.date.value,
          publish_at: opts.publishAt.value ?? '',
          visibility: opts.visibility.value,
          sticky: opts.sticky.value,
          // Send "" (not undefined) when cleared: the update endpoint treats an
          // empty string as an explicit clear and an absent field as no-change,
          // so omitting it left a removed parent silently un-cleared.
          parent_category: opts.parentCategory.value ?? '',
          parent_slug: opts.parentSlug.value ?? '',
          license: opts.license.value ?? undefined,
          cover: opts.cover.value ?? undefined,
        })
        if (result.slug !== opts.slug.value) {
          localStorage.removeItem(oldDraftKey)
          opts.slug.value = result.slug
          opts.slugEditing.value = false
          opts.customSlug.value = ''
          router.replace(`/editor/${opts.selectedSpace.value}/${opts.selectedCategory.value}/${result.slug}`)
        }
      } else {
        const result = await createPost(opts.selectedSpace.value, opts.selectedCategory.value, {
          title: opts.title.value,
          slug: opts.slugManuallyEdited.value ? opts.effectiveSlug.value : undefined,
          tags: opts.tags.value,
          summary: opts.summary.value || undefined,
          draft: opts.draft.value,
          body: opts.body.value,
          publish_at: opts.publishAt.value ?? undefined,
          visibility: opts.visibility.value,
          sticky: opts.sticky.value,
          parent_category: opts.parentCategory.value ?? undefined,
          parent_slug: opts.parentSlug.value ?? undefined,
          license: opts.license.value ?? undefined,
          cover: opts.cover.value ?? undefined,
        })
        opts.slug.value = result.slug
        opts.slugManuallyEdited.value = false
        opts.customSlug.value = ''
        router.replace(`/editor/${opts.selectedSpace.value}/${opts.selectedCategory.value}/${result.slug}`)
      }
      saveStatus.value = 'saved'
      lastSavedAt.value = Date.now()
      opts.versionNote.value = ''
      opts.takeSnapshot()
      opts.draftAutosave.setServerHash(opts.title.value, opts.body.value)
      opts.draftAutosave.clearDraft()
      opts.resetBaseline()
      opts.reloadHistory()
    } catch (e: unknown) {
      opts.error.value = toErrorMessage(e, 'Save failed')
    } finally {
      saving.value = false
    }
  }

  function saveDraft() {
    opts.draft.value = true
    opts.publishAt.value = null
    doSave()
  }

  function publish() {
    opts.draft.value = false
    opts.publishAt.value = null
    doSave()
  }

  function schedule() {
    opts.draft.value = false
    doSave()
  }

  function updatePublished() {
    doSave()
  }

  async function handleDelete() {
    if (!opts.isEditing.value) return
    if (!confirm(`Move "${opts.title.value}" to trash?`)) return

    saving.value = true
    try {
      await deletePost(opts.selectedSpace.value, opts.selectedCategory.value, opts.slug.value)
      router.push('/posts')
    } catch (e: unknown) {
      opts.error.value = toErrorMessage(e, 'Delete failed')
      saving.value = false
    }
  }

  return {
    saving, saveStatus, lastSavedAt, canSave, hasScheduledDate,
    saveDraft, publish, schedule, updatePublished, handleDelete,
  }
}
