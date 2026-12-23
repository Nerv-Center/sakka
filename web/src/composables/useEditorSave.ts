import { ref, computed, watch, getCurrentScope, onScopeDispose, type Ref, type ComputedRef } from 'vue'
import { useRouter, type RouteLocationRaw } from 'vue-router'
import { createPost, updatePost, deletePost, getPost } from '@/api/client'
import { HttpError, SignedOutError } from '@/api/http-error'
import i18n from '@/i18n'
import { readEditorForm, type EditorForm, type EditorFormRefs } from '@/editor/editor-form'
import { toErrorMessage } from '@/utils/error'
import { isPublicationDateValid } from '@/utils/publication-date'
import { useAuth } from './useAuth'
import type { StoredState } from './useEditorState'

export type EditorSaveState = 'loading' | 'saved' | 'dirty' | 'saving' | 'error'
/** What the form lacks before it can be saved. */
export type MissingReason = 'title' | 'space' | 'category' | 'slug' | 'date'

interface UseEditorSaveOptions extends EditorFormRefs {
  loaded?: Ref<boolean>
  slug: Ref<string>
  selectedSpace: Ref<string>
  selectedCategory: Ref<string>
  effectiveSlug: ComputedRef<string>
  isEditing: ComputedRef<boolean>
  postStatus: ComputedRef<string>
  /** Whether the space holds notes or wiki pages, which have no Schedule button. */
  isLiveMode: Ref<boolean>
  /** The stored publish time that does not publish the post; a save with another time ends that. */
  blockedTime: Ref<string | null>
  /** The draft state and publish time the server has. */
  stored: Ref<StoredState | null>
  /** Whether the form takes the time from a page that is not public yet, which makes it a draft. */
  timeRemoved: ComputedRef<boolean>
  /** Whether the user may change only a part of the post; that ends with the block. */
  limitedEditing: Ref<boolean>
  isDirty: Ref<boolean>
  error: Ref<string>
  takeSnapshot: (saved: EditorForm) => void
  resetBaseline: (body: string) => void
  draftAutosave: {
    draftKey: () => string
    setServerHash: (title: string, body: string, saved?: EditorForm) => void
    clearDraft: (key?: string) => void
    persistDraft: () => boolean
  }
  reloadHistory: () => void
}

/** Whether both times are in the same minute. The time field shows no seconds. */
function isSameMinute(a: string, b: string): boolean {
  const minute = (time: string) => Math.floor(Date.parse(time) / 60_000)
  return a === b || minute(a) === minute(b)
}

/**
 * Whether the server refused the save because the session ended, the user has no access, or the post or something
 * it names is gone.
 */
function isRefusal(error: unknown): boolean {
  return (error instanceof HttpError || error instanceof SignedOutError) && [401, 403, 404].includes(error.status)
}

/** Whether the user may no longer open the post. An answer that says nothing about it counts as no. */
async function isGone(space: string, category: string, slug: string): Promise<boolean> {
  try {
    await getPost(space, category, slug)
    return false
  } catch (e: unknown) {
    return e instanceof HttpError && e.status === 404
  }
}

export function useEditorSave(opts: UseEditorSaveOptions) {
  const router = useRouter()
  const { isAdmin } = useAuth()
  const saving = ref(false)
  const saveFailed = ref(false)
  /** A save runs that can close the post to this user, so the page takes no input until it is done. */
  const endingBlock = ref(false)
  const saveState = computed<EditorSaveState>(() => {
    if (opts.loaded?.value === false) return 'loading'
    if (saving.value) return 'saving'
    if (saveFailed.value) return 'error'
    return opts.isDirty.value || !opts.isEditing.value ? 'dirty' : 'saved'
  })
  const saveStatus = ref<'idle' | 'saved'>('idle')
  const lastSavedAt = ref<number | null>(null)
  let pendingSave: Promise<RouteLocationRaw | undefined> | null = null
  let leaving = false
  /** The error of a save that the server refuses again while the form stays the same, or null. */
  let refusal: string | null = null
  let refusalShown = false
  let formChanges = 0
  watch(() => readEditorForm(opts), () => { formChanges++; refusal = null; refusalShown = false }, { flush: 'sync' })
  let deleted = false
  let disposed = false
  if (getCurrentScope()) onScopeDispose(() => { disposed = true })
  /** The first thing the form still needs before it can be saved, in the order the form asks for them; null when complete. */
  const missingReason = computed<MissingReason | null>(() => {
    if (!opts.title.value.trim()) return 'title'
    if (!opts.selectedSpace.value) return 'space'
    if (!opts.selectedCategory.value) return 'category'
    if (!opts.effectiveSlug.value) return 'slug'
    if (!isPublicationDateValid(opts.date.value)) return 'date'
    return null
  })
  const canSave = computed(() => !disposed && opts.loaded?.value !== false && !saving.value && missingReason.value === null)
  const hasScheduledDate = computed(() => !!opts.publishAt.value &&
    new Date(opts.publishAt.value) > new Date())

  function isCurrentDocument(space: string, category: string, slug: string) {
    return !disposed && space === opts.selectedSpace.value &&
      category === opts.selectedCategory.value && slug === opts.slug.value
  }

  async function doSave(action?: 'draft' | 'publish' | 'schedule', renameTo?: string): Promise<RouteLocationRaw | undefined> {
    if (!canSave.value) return
    const before = readEditorForm(opts)
    const sent = { ...before, tags: [...before.tags] }
    const blockedTime = opts.blockedTime.value
    // The time of a blocked post says when to publish it, also after the server made it a draft.
    const time = blockedTime === null ? null : before.publishAt
    const hasOldTime = blockedTime !== null && time !== null && isSameMinute(time, blockedTime)
    const hasNewTime = time !== null && !hasOldTime && new Date(time) > new Date()
    if (action === undefined && opts.timeRemoved.value) action = 'draft'
    if (action === 'draft' && before.draft && hasNewTime && opts.isLiveMode.value) action = 'schedule'
    if (action) sent.draft = action === 'draft'
    // A blocked draft leaves that state only for a time still to come, or for none. Any other time is not saved.
    // An administrator could not open the draft of another author without its blocked time.
    const staysBlocked = blockedTime !== null && (action === 'draft'
      ? opts.limitedEditing.value || (before.draft && time !== null && !hasNewTime)
      : action === undefined && opts.limitedEditing.value && opts.isLiveMode.value && time === null)
    if (action === 'publish' || (action === 'draft' && !staysBlocked)) sent.publishAt = null
    else if (staysBlocked || hasOldTime) sent.publishAt = blockedTime
    const endsBlock = blockedTime !== null && sent.publishAt !== blockedTime
    // An administrator may still open the post of another author once it is published.
    const publishes = !sent.draft && (sent.publishAt === null || new Date(sent.publishAt) <= new Date())
    const space = opts.selectedSpace.value, category = opts.selectedCategory.value
    const oldSlug = opts.slug.value, editing = opts.isEditing.value
    const effectiveSlug = opts.effectiveSlug.value
    const oldDraftKey = opts.draftAutosave.draftKey()
    const changesBefore = formChanges
    saving.value = true
    endingBlock.value = endsBlock && opts.limitedEditing.value && !publishes
    saveFailed.value = false
    opts.error.value = ''
    // Keep recovery available throughout a slow or failed request.
    opts.draftAutosave.persistDraft()
    const stillCurrent = () => isCurrentDocument(space, category, oldSlug)
    try {
      const common = {
        byline: sent.byline, title: sent.title, tags: sent.tags, summary: sent.summary || undefined,
        draft: sent.draft, body: sent.body, visibility: sent.visibility,
        sticky: sent.sticky, license: sent.license ?? undefined, cover: sent.cover ?? undefined,
      }
      const result = editing
        ? await updatePost(space, category, oldSlug, {
          ...common, summary: sent.summary, license: sent.license ?? '', cover: sent.cover ?? '',
          slug: renameTo ?? (sent.slugEditing && sent.customSlug !== oldSlug ? sent.customSlug : undefined),
          note: sent.versionNote || undefined, date: sent.date,
          publish_at: sent.publishAt ?? '',
          parent_category: sent.parentCategory ?? '', parent_slug: sent.parentSlug ?? '',
        })
        : await createPost(space, category, {
          ...common, slug: sent.slugManuallyEdited ? effectiveSlug : undefined,
          date: sent.date || undefined,
          publish_at: sent.publishAt ?? undefined,
          parent_category: sent.parentCategory ?? undefined, parent_slug: sent.parentSlug ?? undefined,
        })
      if (!stillCurrent()) return
      // Only acknowledge submitted fields. Never overwrite later edits.
      if (opts.draft.value === before.draft) opts.draft.value = sent.draft
      if (opts.publishAt.value === before.publishAt) opts.publishAt.value = sent.publishAt
      opts.stored.value = { draft: sent.draft, publishAt: sent.publishAt }
      if (endsBlock) {
        opts.blockedTime.value = null
        opts.limitedEditing.value = false
      }
      if (opts.versionNote.value === sent.versionNote) opts.versionNote.value = ''
      sent.versionNote = ''
      if (!editing || result.slug !== oldSlug) {
        opts.slug.value = result.slug
        if (opts.customSlug.value === before.customSlug) {
          opts.customSlug.value = ''
          opts.slugEditing.value = false
          opts.slugManuallyEdited.value = false
        }
        sent.customSlug = ''
        sent.slugEditing = false
        sent.slugManuallyEdited = false
      }
      opts.takeSnapshot(sent)
      opts.draftAutosave.setServerHash(sent.title, sent.body, sent)
      opts.resetBaseline(sent.body)
      if (opts.isDirty.value) {
        // Write the new-key copy first when a create/rename changes identity.
        if (opts.draftAutosave.persistDraft() && oldDraftKey !== opts.draftAutosave.draftKey()) {
          opts.draftAutosave.clearDraft(oldDraftKey)
        }
      } else opts.draftAutosave.clearDraft(oldDraftKey)
      refusal = null
      refusalShown = false
      saveStatus.value = 'saved'
      lastSavedAt.value = Date.now()
      if (endsBlock) {
        if (await isGone(space, category, result.slug)) return { path: `/s/${space}/posts`, state: { saved: true } }
        if (!isCurrentDocument(space, category, result.slug)) return
      }
      opts.reloadHistory()
      if (!editing || result.slug !== oldSlug) {
        return `/editor/${space}/${category}/${result.slug}`
      }
    } catch (e: unknown) {
      refusal = isRefusal(e) && formChanges === changesBefore ? toErrorMessage(e, 'Save failed') : null
      if (refusal === null) refusalShown = false
      if (stillCurrent()) {
        saveFailed.value = true
        opts.error.value = toErrorMessage(e, 'Save failed')
      }
    } finally {
      if (!disposed) saving.value = false
    }
  }

  async function save(action?: 'draft' | 'publish' | 'schedule', renameTo?: string) {
    if (pendingSave) return
    leaving = false
    const operation = doSave(action, renameTo)
    pendingSave = operation
    try {
      const target = await operation
      pendingSave = null
      if (target && !leaving && !disposed) await router.replace(target)
    } finally { endingBlock.value = false }
  }

  /** Waits for a running save. False when the editor has moved to another document since, or is about to. */
  async function finishPendingSave(): Promise<boolean> {
    if (!pendingSave) return true
    const space = opts.selectedSpace.value, category = opts.selectedCategory.value, slug = opts.slug.value
    const target = await pendingSave
    return !target && !leaving && isCurrentDocument(space, category, slug)
  }

  async function renameSlug(newSlug: string) {
    if (!await finishPendingSave()) return
    if (missingReason.value) {
      opts.error.value = i18n.global.t(`editor.tabStrip.missing.${missingReason.value}`)
      return
    }
    await save(opts.postStatus.value === 'draft' ? 'draft' : undefined, newSlug)
  }

  /**
   * Waits for a running save, and saves a page whose time was removed: the server would still publish it. False when
   * that failed. When the same save would be refused again, an attempt may leave once the error has been shown.
   */
  async function prepareToLeave(): Promise<boolean> {
    const shownBefore = refusalShown
    // Wait only for the write, never its follow-up route replacement.
    leaving = true
    while (pendingSave) await pendingSave
    if (!opts.timeRemoved.value || deleted) return true
    if (refusal !== null) return leaveAfterRefusal(refusal, shownBefore)
    if (missingReason.value) {
      leaving = false
      opts.error.value = i18n.global.t(`editor.tabStrip.missing.${missingReason.value}`)
      return false
    }
    const operation = doSave()
    pendingSave = operation
    await operation
    pendingSave = null
    if (!opts.timeRemoved.value) return true
    if (refusal !== null) return leaveAfterRefusal(refusal, shownBefore)
    // The editor stays open, so a later save may change its address again.
    leaving = false
    return false
  }

  /** Shows the error, unless it was shown before this attempt to leave began. */
  function leaveAfterRefusal(message: string, shownBefore: boolean): boolean {
    if (shownBefore && refusalShown) return true
    refusalShown = true
    leaving = false
    opts.error.value = message
    return false
  }

  async function duplicate() {
    if (!opts.isEditing.value || !canSave.value || pendingSave) return
    const source = readEditorForm(opts)
    const space = opts.selectedSpace.value
    const category = opts.selectedCategory.value
    const slug = opts.slug.value
    leaving = false
    saving.value = true
    opts.error.value = ''
    const stillCurrent = () => isCurrentDocument(space, category, slug)
    const operation = (async (): Promise<string | undefined> => {
      try {
        const created = await createPost(space, category, {
          title: `${source.title} (copy)`,
          slug: `${slug}-copy-${crypto.randomUUID().slice(0, 8)}`,
          body: source.body,
          tags: source.tags,
          summary: source.summary,
          byline: source.byline,
          draft: true,
          visibility: 'private',
          sticky: false,
          parent_category: source.parentCategory,
          parent_slug: source.parentSlug,
          license: source.license ?? undefined,
          cover: source.cover ?? undefined,
        })
        if (stillCurrent()) return `/editor/${space}/${category}/${created.slug}`
      } catch (e: unknown) {
        if (stillCurrent()) opts.error.value = toErrorMessage(e, 'Duplicate failed')
      } finally {
        if (!disposed) saving.value = false
      }
    })()
    pendingSave = operation
    const target = await operation
    pendingSave = null
    if (target && !leaving && !disposed) await router.push(target)
  }

  async function handleDelete() {
    if (!opts.isEditing.value || disposed) return
    if (!await finishPendingSave() || saving.value) return
    const question = isAdmin.value ? 'kanri.panels.postsPanel.moveToTrashConfirmOne' : 'kanri.panels.postsPanel.moveToTrashConfirmOneNonAdmin'
    if (!confirm(i18n.global.t(question, { title: opts.title.value }))) return
    saving.value = true
    try {
      await deletePost(opts.selectedSpace.value, opts.selectedCategory.value, opts.slug.value)
      if (disposed) return
      deleted = true
      opts.draftAutosave.clearDraft()
      await router.push('/posts')
    } catch (e: unknown) {
      if (!disposed) { opts.error.value = toErrorMessage(e, 'Delete failed'); saving.value = false }
    }
  }
  return {
    saving, endingBlock, saveState, saveStatus, lastSavedAt, canSave, missingReason, hasScheduledDate,
    saveDraft: () => save('draft'), publish: () => save('publish'),
    schedule: () => save('schedule'), updatePublished: () => save(), duplicate, handleDelete, prepareToLeave,
    renameSlug,
  }
}
