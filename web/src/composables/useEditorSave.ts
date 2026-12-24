import { ref, computed, shallowRef, getCurrentScope, onScopeDispose, type Ref, type ComputedRef } from 'vue'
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
  /** The stored publish time that does not publish the post; a save with another time ends that. */
  blockedTime: Ref<string | null>
  /** What this editor loaded or last saved; a save sends these fields only when they differ from it. */
  stored: Ref<StoredState | null>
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

/** Whether the user may no longer open the post. An answer that says nothing about it counts as no. */
async function isGone(space: string, category: string, slug: string): Promise<boolean> {
  try {
    await getPost(space, category, slug)
    return false
  } catch (e: unknown) {
    return e instanceof HttpError && e.status === 404
  }
}

/** Whether the server refused the request. After any other failure it may have stored the post. */
function isRefusal(e: unknown): boolean {
  return e instanceof SignedOutError || (e instanceof HttpError && e.status >= 400 && e.status < 500)
}

export function useEditorSave(opts: UseEditorSaveOptions) {
  const router = useRouter()
  const { isAdmin } = useAuth()
  const saving = ref(false)
  /** `publishNow` or `scheduleFor` runs, from the save of the text to the answer. */
  const releasing = ref(false)
  const busy = computed(() => saving.value || releasing.value)
  const saveFailed = ref(false)
  /** The form of the last save when it is not known whether the server stored it, or null. */
  const unconfirmed = shallowRef<EditorForm | null>(null)
  /** A save runs that can close the post to this user, so the page takes no input until it is done. */
  const endingBlock = ref(false)
  const saveState = computed<EditorSaveState>(() => {
    if (opts.loaded?.value === false) return 'loading'
    if (busy.value) return 'saving'
    if (saveFailed.value) return 'error'
    return opts.isDirty.value || !opts.isEditing.value ? 'dirty' : 'saved'
  })
  const saveStatus = ref<'idle' | 'saved'>('idle')
  const lastSavedAt = ref<number | null>(null)
  let pendingSave: Promise<RouteLocationRaw | undefined> | null = null
  let pendingRelease: Promise<void> | null = null
  let leaving = false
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
  const isReady = computed(() => !disposed && opts.loaded?.value !== false && !saving.value && missingReason.value === null)
  const canSave = computed(() => isReady.value && !releasing.value)
  const hasScheduledDate = computed(() => !!opts.publishAt.value &&
    new Date(opts.publishAt.value) > new Date())

  function isCurrentDocument(space: string, category: string, slug: string) {
    return !disposed && space === opts.selectedSpace.value &&
      category === opts.selectedCategory.value && slug === opts.slug.value
  }

  /** Takes what the server has as the stored state, and into the form where `isUnchanged` says that the user changed nothing. */
  function takeState(state: StoredState, isUnchanged: (key: keyof StoredState) => boolean) {
    if (isUnchanged('draft')) opts.draft.value = state.draft
    if (isUnchanged('publishAt')) opts.publishAt.value = state.publishAt
    if (isUnchanged('visibility')) opts.visibility.value = state.visibility
    opts.stored.value = { ...state }
  }

  /** Reads the state of the post after a save without an answer. False when that fails, or the editor has moved on. */
  async function readState(last: EditorForm): Promise<boolean> {
    const space = opts.selectedSpace.value, category = opts.selectedCategory.value, slug = opts.slug.value
    saving.value = true
    saveFailed.value = false
    opts.error.value = ''
    opts.draftAutosave.persistDraft()
    try {
      const post = await getPost(space, category, slug)
      if (!isCurrentDocument(space, category, slug)) return false
      const publishAt = post.publish_at ?? null, stored = opts.stored.value
      takeState({ draft: post.draft, publishAt, visibility: post.visibility },
        key => opts[key].value === last[key] && (stored === null || last[key] === stored[key]))
      opts.blockedTime.value = post.schedule_blocked ? publishAt : null
      opts.limitedEditing.value = post.limited_editing === true
      unconfirmed.value = null
      return true
    } catch (e: unknown) {
      if (isCurrentDocument(space, category, slug)) {
        saveFailed.value = true
        opts.error.value = toErrorMessage(e, 'Save failed')
      }
      return false
    } finally {
      if (!disposed) saving.value = false
    }
  }

  /** `newTime` schedules the post for that time, also when it is the blocked one. */
  async function doSave(action?: 'draft' | 'publish' | 'schedule', renameTo?: string, newTime?: string): Promise<RouteLocationRaw | undefined> {
    if (!isReady.value) return
    if (unconfirmed.value) {
      const wasDraft = opts.draft.value
      if (!await readState(unconfirmed.value)) return
      // The save without an answer took the draft state away, so this one saves only the text.
      if (action === 'draft' && wasDraft && !opts.draft.value) action = undefined
    }
    return send(action, renameTo, newTime)
  }

  async function send(action?: 'draft' | 'publish' | 'schedule', renameTo?: string, newTime?: string): Promise<RouteLocationRaw | undefined> {
    if (!isReady.value) return
    const before = readEditorForm(opts)
    const sent = { ...before, tags: [...before.tags] }
    const blockedTime = opts.blockedTime.value
    // The time of a blocked post says when to publish it, also after the server made it a draft.
    const time = blockedTime === null ? null : before.publishAt
    const hasOldTime = blockedTime !== null && time !== null && isSameMinute(time, blockedTime)
    const hasNewTime = time !== null && !hasOldTime && new Date(time) > new Date()
    if (action) sent.draft = action === 'draft'
    // A blocked draft leaves that state only for a time still to come, or for none. Any other time is not saved.
    // An administrator could not open the draft of another author without its blocked time.
    const staysBlocked = blockedTime !== null && (action === 'draft'
      ? opts.limitedEditing.value || (before.draft && time !== null && !hasNewTime)
      : action === undefined && opts.limitedEditing.value && time === null)
    // The time field shows no seconds, so an unchanged time keeps its stored text.
    if (newTime !== undefined) sent.publishAt = before.publishAt && isSameMinute(newTime, before.publishAt) ? before.publishAt : newTime
    else if (action === 'publish' || (action === 'draft' && !staysBlocked)) sent.publishAt = null
    else if (staysBlocked || hasOldTime) sent.publishAt = blockedTime
    const endsBlock = blockedTime !== null && (newTime !== undefined || sent.publishAt !== blockedTime)
    // An administrator may still open the post of another author once it is published.
    const publishes = !sent.draft && (sent.publishAt === null || new Date(sent.publishAt) <= new Date())
    const stored = opts.stored.value
    const timeChanged = sent.publishAt !== stored?.publishAt
    // The server may have made the post a draft meanwhile, and a draft is not published at its time.
    const sendsDraft = stored === null || action === 'publish' || action === 'schedule' || sent.draft !== stored.draft || (timeChanged && sent.publishAt !== null)
    const space = opts.selectedSpace.value, category = opts.selectedCategory.value
    const oldSlug = opts.slug.value, editing = opts.isEditing.value
    const effectiveSlug = opts.effectiveSlug.value
    const oldDraftKey = opts.draftAutosave.draftKey()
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
        body: sent.body,
        sticky: sent.sticky, license: sent.license ?? undefined, cover: sent.cover ?? undefined,
      }
      const result = editing
        ? await updatePost(space, category, oldSlug, {
          ...common, summary: sent.summary, license: sent.license ?? '', cover: sent.cover ?? '',
          slug: renameTo ?? (sent.slugEditing && sent.customSlug !== oldSlug ? sent.customSlug : undefined),
          note: sent.versionNote || undefined, date: sent.date,
          visibility: sent.visibility === stored?.visibility ? undefined : sent.visibility,
          draft: sendsDraft ? sent.draft : undefined,
          // Without a time the server publishes a post that is no draft any more at once.
          publish_at: (sendsDraft && !sent.draft) || timeChanged ? sent.publishAt ?? '' : undefined,
          reschedule: newTime === undefined ? undefined : true,
          parent_category: sent.parentCategory ?? '', parent_slug: sent.parentSlug ?? '',
        })
        : await createPost(space, category, {
          ...common, slug: sent.slugManuallyEdited ? effectiveSlug : undefined,
          date: sent.date || undefined,
          publish_at: sent.publishAt ?? undefined, draft: sent.draft, visibility: sent.visibility,
          parent_category: sent.parentCategory ?? undefined, parent_slug: sent.parentSlug ?? undefined,
        })
      if (!stillCurrent()) return
      // Somebody else may have changed these since the post was opened. Never overwrite later edits.
      const saved: StoredState = { draft: result.draft, publishAt: result.publish_at ?? null, visibility: result.visibility }
      takeState(saved, key => opts[key].value === before[key])
      Object.assign(sent, saved)
      const blockEnded = endsBlock || (blockedTime !== null && saved.publishAt !== blockedTime)
      if (blockEnded) {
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
      saveStatus.value = 'saved'
      lastSavedAt.value = Date.now()
      if (blockEnded) {
        if (await isGone(space, category, result.slug)) return { path: `/s/${space}/posts`, state: { saved: true } }
        if (!isCurrentDocument(space, category, result.slug)) return
      }
      opts.reloadHistory()
      if (!editing || result.slug !== oldSlug) {
        return `/editor/${space}/${category}/${result.slug}`
      }
    } catch (e: unknown) {
      if (stillCurrent()) {
        saveFailed.value = true
        opts.error.value = toErrorMessage(e, 'Save failed')
        if (editing && !isRefusal(e)) unconfirmed.value = before
      }
    } finally {
      if (!disposed) saving.value = false
    }
  }

  async function save(action?: 'draft' | 'publish' | 'schedule', renameTo?: string) {
    if (pendingSave || pendingRelease) return
    leaving = false
    try {
      const target = await run(action, renameTo)
      if (target && !leaving && !disposed) await router.replace(target)
    } finally { endingBlock.value = false }
  }

  async function run(...request: Parameters<typeof doSave>) {
    pendingSave = doSave(...request)
    try { return await pendingSave } finally { pendingSave = null }
  }

  /**
   * Publishes a post that a publish time hides, or gives it another time. Text that is not saved yet is saved first;
   * when that fails, the post stays as it is.
   */
  async function release(action: 'publish' | 'schedule', time?: string) {
    if ((!canSave.value && !pendingSave) || pendingRelease) return
    leaving = false
    releasing.value = true
    let target: RouteLocationRaw | undefined
    pendingRelease = (async () => {
      while (pendingSave) await pendingSave
      const space = opts.selectedSpace.value, category = opts.selectedCategory.value, slug = opts.slug.value
      if (opts.isDirty.value) {
        target = await run(opts.postStatus.value === 'draft' ? 'draft' : undefined)
        // A target says that this save gave the post another slug.
        if (saveFailed.value || !isCurrentDocument(space, category, target ? opts.slug.value : slug)) return
      }
      target = await run(action, undefined, time) ?? target
    })()
    try { await pendingRelease } finally { pendingRelease = null; releasing.value = false }
    // Leaving the page waits for `pendingRelease`, so this comes after it.
    try { if (target && !leaving && !disposed) await router.replace(target) } finally { endingBlock.value = false }
  }

  /** Waits for a running save. False when the editor has moved to another document since, or is about to. */
  async function finishPendingSave(): Promise<boolean> {
    if (!pendingSave && !pendingRelease) return true
    const space = opts.selectedSpace.value, category = opts.selectedCategory.value, slug = opts.slug.value
    if (pendingRelease) await pendingRelease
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

  async function prepareToLeave() {
    // Wait only for the write, never its follow-up route replacement.
    leaving = true
    while (pendingSave || pendingRelease) await (pendingSave ?? pendingRelease)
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
      opts.draftAutosave.clearDraft()
      await router.push('/posts')
    } catch (e: unknown) {
      if (!disposed) { opts.error.value = toErrorMessage(e, 'Delete failed'); saving.value = false }
    }
  }
  return {
    saving: busy, unconfirmed: computed(() => unconfirmed.value !== null), endingBlock, saveState, saveStatus, lastSavedAt, canSave, missingReason, hasScheduledDate,
    saveDraft: () => save('draft'), publish: () => save('publish'),
    schedule: () => save('schedule'), updatePublished: () => save(), duplicate, handleDelete, prepareToLeave,
    renameSlug, publishNow: () => release('publish'), scheduleFor: (time: string) => release('schedule', time),
  }
}
