import { ref, computed, shallowRef, getCurrentScope, onScopeDispose, type Ref, type ComputedRef } from 'vue'
import { useRouter, type RouteLocationRaw } from 'vue-router'
import { createPost, updatePost, deletePost, getPost } from '@/api/client'
import { HttpError, SignedOutError } from '@/api/http-error'
import i18n from '@/i18n'
import { readEditorForm, type EditorForm, type EditorFormRefs } from '@/editor/editor-form'
import { isSamePublication, mayRepeatAutomatically, maySendAgain, prepare, refusal, type PostState, type SaveRequest } from '@/editor/post-state'
import { toErrorMessage } from '@/utils/error'
import { isPublicationDateValid } from '@/utils/publication-date'
import { useAuth } from './useAuth'
import type { SavedPost } from '@/api/types'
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
  /** What the server had when this editor last heard from it. A save is stored only while that is still so. */
  stored: Ref<StoredState | null>
  /** What the form had in the saves without an answer since then. */
  unconfirmed: Ref<StoredState[]>
  /** Whether posts in the space save without a button. */
  savesItself: () => boolean
  /** Whether the user may change only a part of the post; that ends with the block. */
  limitedEditing: Ref<boolean>
  isDirty: Ref<boolean>
  /** Why the last pressed button did nothing, and errors outside of saving. Automatic saves leave it alone. */
  error: Ref<string>
  takeSnapshot: (saved: EditorForm) => void
  /** Compares the form with this state from now on, and with the last snapshot in all other fields. */
  snapshotState: (state: StoredState) => void
  resetBaseline: (body: string) => void
  draftAutosave: {
    draftKey: () => string
    setServerHash: (title: string, body: string, saved?: EditorForm) => void
    clearDraft: (key?: string) => void
    persistDraft: () => boolean
  }
  reloadHistory: () => void
}

/** Whether the server stored nothing because the post is not what the request expected. */
function hasChanged(e: unknown): e is HttpError {
  return e instanceof HttpError && e.status === 409 && e.code === 'post_changed'
}

/** The list of the space's posts, which says that the post was saved if it was. */
function postList(space: string, saved: boolean): RouteLocationRaw {
  return { path: `/s/${space}/posts`, ...(saved ? { state: { saved } } : {}) }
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
  /** The last save failed because the post had changed. The next one asks for something else than that one did. */
  const postChanged = ref(false)
  /** A save was refused because the post had changed, and none has been stored since. The form may have a state that was refused. */
  const refusedByChange = ref(false)
  /** Why the last automatic save failed. */
  const autosaveError = ref('')
  /** A reason in `error` that says something is not saved, and what is left of it once a save has stored that. */
  let unsavedReason: { shown: string, rest: string } | null = null
  /** What a button that got no answer asked for, and the error it left in `error`. */
  let unanswered: { asked: PostState, shown: string } | null = null
  /**
   * What the post was before a change after which an automatic save would give the text to more people, or null. While it is set,
   * only the button for that saves: no automatic save, and no other button takes unsaved text along.
   */
  let stateBeforeWait: PostState | null = null
  /** How often a save found that the post had changed, and showed its new state. */
  let changesShown = 0
  /** A save got no answer since the last one that was stored, so the server may have another text than the form. */
  const isUnsure = ref(false)
  /** The form of a save without an answer that may have closed the post to this administrator, or null. */
  const closing = shallowRef<EditorForm | null>(null)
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

  function storedState(): PostState | null {
    return opts.stored.value && { ...opts.stored.value, isBlocked: opts.blockedTime.value !== null }
  }

  /**
   * Whether the user changed the field since the server's state was last known. A save without an answer may have changed
   * it there, so a form that has gone back to the last known state is a change too.
   */
  function isChanged(key: keyof StoredState): boolean {
    return [opts.stored.value, ...opts.unconfirmed.value].some(known => known !== null && opts[key].value !== known[key])
  }

  /** Takes what the server has as the stored state, and into the form where the user changed nothing. */
  function takeState(state: StoredState, isUnchanged: (key: keyof StoredState) => boolean) {
    if (isUnchanged('draft')) opts.draft.value = state.draft
    if (isUnchanged('publishAt')) opts.publishAt.value = state.publishAt
    if (isUnchanged('visibility')) opts.visibility.value = state.visibility
    opts.stored.value = { ...state }
    opts.unconfirmed.value = []
    closing.value = null
  }

  /** Reads the state of a post that is not what the last request expected. */
  async function readState(space: string, category: string, slug: string) {
    const post = await getPost(space, category, slug)
    if (!isCurrentDocument(space, category, slug)) return
    const publishAt = post.publish_at ?? null
    const changed = { draft: isChanged('draft'), publishAt: isChanged('publishAt'), visibility: isChanged('visibility') }
    // A new time says that the post is to be published then, which a draft is not.
    if (changed.publishAt && opts.publishAt.value && !opts.draft.value) changed.draft = true
    const state = { draft: post.draft, publishAt, visibility: post.visibility }
    takeState(state, key => !changed[key])
    changesShown++
    opts.snapshotState(state)
    opts.blockedTime.value = post.schedule_blocked ? publishAt : null
    opts.limitedEditing.value = post.limited_editing === true
    if (unanswered?.shown === opts.error.value && isSamePublication(unanswered.asked, storedState()!) && unanswered.asked.visibility === state.visibility) opts.error.value = ''
    opts.draftAutosave.persistDraft()
  }

  /** A save that asks for a draft takes its publish time away. Posts that save by themselves have no button for that. */
  const draftSave = (): SaveRequest => opts.postStatus.value === 'draft' && !opts.savesItself() ? { action: 'draft' } : {}

  const prepared = (request: SaveRequest) => prepare(readEditorForm(opts), request, opts.blockedTime.value, opts.limitedEditing.value)

  /** Says what the request did not do because the post had changed from `from` to `to`. */
  function showRefusal(request: SaveRequest, from: PostState | null, to: PostState | null) {
    const reasons = refusal(request, from, to, opts.savesItself(), opts.isDirty.value || isUnsure.value).map(key => i18n.global.t(`editor.${key}`))
    const message = reasons.join(' ')
    autosaveError.value = request.isAutomatic ? message : ''
    if (request.isAutomatic) return
    opts.error.value = message
    unsavedReason = { shown: message, rest: reasons[0]! }
  }

  /** Says that an automatic save did not run, in addition to an error that does not say so. */
  function showUnsaved(before: PostState) {
    const unsaved = i18n.global.t('editor.changesNotSaved')
    if (opts.error.value.includes(unsaved) || autosaveError.value.includes(unsaved)) return
    if (opts.error.value) autosaveError.value = unsaved
    else showRefusal({ isAutomatic: true }, before, storedState())
  }

  /**
   * Saves the post, which must have the state this editor knows. When it has another one by now, the save is carried out
   * all the same if that changes nothing the user has not seen; otherwise it fails, and the form shows the new state.
   */
  async function doSave(request: SaveRequest = {}): Promise<RouteLocationRaw | undefined> {
    if (!isReady.value) return
    const space = opts.selectedSpace.value, category = opts.selectedCategory.value, slug = opts.slug.value
    const stillCurrent = () => isCurrentDocument(space, category, slug)
    saving.value = true
    saveFailed.value = false
    postChanged.value = false
    autosaveError.value = ''
    if (!request.isAutomatic) {
      opts.error.value = ''
      unsavedReason = unanswered = null
    }
    // Keep recovery available throughout a slow or failed request.
    opts.draftAutosave.persistDraft()
    let known: PostState | null = null, now: PostState | null = null
    try {
      const first = prepared(request), automatic = prepared({ isAutomatic: true })
      try { return await send(first, request) } catch (e: unknown) {
        if (!hasChanged(e) || !stillCurrent()) throw e
        const choseVisibility = isChanged('visibility')
        const before = storedState()
        await readState(space, category, slug)
        if (!stillCurrent()) return
        known = before
        now = storedState()
        if (!known || !now) throw e
        const maySaveItself = mayRepeatAutomatically(automatic, known, prepared({ isAutomatic: true }), now, unanswered?.asked ?? null)
        const mayRepeat = request.isAutomatic ? maySaveItself : maySendAgain(request, first, known, now, choseVisibility)
        if (missingReason.value !== null || !mayRepeat) {
          if (!maySaveItself) stateBeforeWait ??= known
          throw e
        }
        known = now = null
        return await send(prepared(request), request)
      }
    } catch (e: unknown) {
      if (stillCurrent()) {
        saveFailed.value = true
        if (hasChanged(e)) {
          postChanged.value = refusedByChange.value = true
          showRefusal(request, known, now)
        } else if (request.isAutomatic) autosaveError.value = toErrorMessage(e, 'Save failed')
        else {
          opts.error.value = toErrorMessage(e, 'Save failed')
          const onlySaves = !request.asked && !request.renameTo && (!request.action || request.action === 'draft')
          if (onlySaves) unsavedReason = { shown: opts.error.value, rest: '' }
        }
      }
    } finally {
      if (!disposed) saving.value = false
    }
  }

  async function send({ before, sent, endsBlock }: ReturnType<typeof prepare>, request: SaveRequest): Promise<RouteLocationRaw | undefined> {
    const stored = storedState(), wasBlocked = opts.blockedTime.value !== null
    // An administrator may still open the post of another author once it is published.
    const publishes = !sent.draft && (sent.publishAt === null || new Date(sent.publishAt) <= new Date())
    const space = opts.selectedSpace.value, category = opts.selectedCategory.value
    const oldSlug = opts.slug.value, editing = opts.isEditing.value
    const effectiveSlug = opts.effectiveSlug.value
    const oldDraftKey = opts.draftAutosave.draftKey()
    const mayClose = endsBlock && opts.limitedEditing.value
    endingBlock.value = mayClose && !publishes
    const common = {
      byline: sent.byline, title: sent.title, tags: sent.tags, summary: sent.summary || undefined,
      body: sent.body,
      sticky: sent.sticky, license: sent.license ?? undefined, cover: sent.cover ?? undefined,
    }
    let result: SavedPost
    try {
      result = editing
        ? await updatePost(space, category, oldSlug, {
          ...common, summary: sent.summary, license: sent.license ?? '', cover: sent.cover ?? '',
          slug: request.renameTo === oldSlug ? undefined : request.renameTo,
          note: sent.versionNote || undefined, date: sent.date,
          draft: sent.draft, publish_at: sent.publishAt ?? '', visibility: sent.visibility,
          expected_state: stored === null ? undefined : {
            draft: stored.draft, publish_at: stored.publishAt ?? '', visibility: stored.visibility, schedule_blocked: stored.isBlocked,
          },
          reschedule: request.newTime === undefined ? undefined : true,
          parent_category: sent.parentCategory ?? '', parent_slug: sent.parentSlug ?? '',
        })
        : await createPost(space, category, {
          ...common, slug: sent.slugManuallyEdited ? effectiveSlug : undefined,
          date: sent.date || undefined,
          publish_at: sent.publishAt ?? undefined, draft: sent.draft, visibility: sent.visibility,
          parent_category: sent.parentCategory ?? undefined, parent_slug: sent.parentSlug ?? undefined,
        })
    } catch (e: unknown) {
      if (!editing || !isCurrentDocument(space, category, oldSlug)) throw e
      if (!isRefusal(e)) {
        isUnsure.value = true
        const { draft, publishAt, visibility } = before
        if (!opts.unconfirmed.value.some(known => known.draft === draft && known.publishAt === publishAt && known.visibility === visibility)) {
          opts.unconfirmed.value = [...opts.unconfirmed.value, { draft, publishAt, visibility }]
        }
        if (mayClose) closing.value = before
        if (request.action === 'publish' || request.action === 'schedule') {
          unanswered = { asked: { draft: sent.draft, publishAt: sent.publishAt, visibility: sent.visibility, isBlocked: false }, shown: toErrorMessage(e, 'Save failed') }
        }
      } else if (e instanceof HttpError && e.status === 404 && closing.value && JSON.stringify(closing.value) === JSON.stringify(before)) {
        // The save without an answer probably ended the block, which closed the post to this administrator. The post may
        // also be gone for another reason, so the form stays unsaved and leaving the page keeps a copy of it.
        closing.value = null
        return postList(space, false)
      }
      throw e
    }
    if (!isCurrentDocument(space, category, oldSlug)) return
    const saved: StoredState = { draft: result.draft, publishAt: result.publish_at ?? null, visibility: result.visibility }
    // Never overwrite later edits.
    takeState(saved, key => opts[key].value === before[key])
    isUnsure.value = refusedByChange.value = false
    stateBeforeWait = null
    if (unsavedReason?.shown === opts.error.value) opts.error.value = unsavedReason.rest
    unsavedReason = unanswered = null
    Object.assign(sent, saved)
    const blockEnded = wasBlocked && !result.schedule_blocked
    opts.blockedTime.value = result.schedule_blocked ? saved.publishAt : null
    if (blockEnded) opts.limitedEditing.value = false
    if (opts.versionNote.value === sent.versionNote) opts.versionNote.value = ''
    sent.versionNote = ''
    if (!editing || result.slug !== oldSlug) {
      opts.slug.value = result.slug
      if (opts.customSlug.value === before.customSlug) {
        opts.customSlug.value = ''
        opts.slugEditing.value = false
        opts.slugManuallyEdited.value = false
      }
      sent.slugManuallyEdited = false
    }
    sent.customSlug = ''
    sent.slugEditing = false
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
      if (await isGone(space, category, result.slug)) return postList(space, true)
      if (!isCurrentDocument(space, category, result.slug)) return
    }
    opts.reloadHistory()
    if (!editing || result.slug !== oldSlug) {
      return `/editor/${space}/${category}/${result.slug}`
    }
  }

  async function save(request?: SaveRequest) {
    if (pendingSave || pendingRelease) return
    if (request?.isAutomatic && stateBeforeWait) return showUnsaved(stateBeforeWait)
    leaving = false
    try {
      const target = await run(request)
      if (target && !leaving && !disposed) await router.replace(target)
    } finally { endingBlock.value = false }
  }

  async function run(request?: SaveRequest) {
    pendingSave = doSave(request)
    try { return await pendingSave } finally { pendingSave = null }
  }

  /**
   * Publishes a post that a publish time hides, or gives it another time. Text that is not saved yet is saved first;
   * when that fails, the post stays as it is. It also stays when a save that was still running finds that the post has
   * changed, because the button asked for what the form showed, and while unsaved text waits for the button that saves it.
   */
  async function release(action: 'publish' | 'schedule', time?: string) {
    if ((!canSave.value && !pendingSave) || pendingRelease) return
    leaving = false
    releasing.value = true
    let target: RouteLocationRaw | undefined
    const shown = storedState(), changesBefore = changesShown
    pendingRelease = (async () => {
      while (pendingSave) await pendingSave
      if (disposed) return
      if (changesShown !== changesBefore) return showRefusal({ action }, shown, storedState())
      if (stateBeforeWait && opts.isDirty.value) return showRefusal({ action }, stateBeforeWait, storedState())
      const space = opts.selectedSpace.value, category = opts.selectedCategory.value, slug = opts.slug.value
      if (opts.isDirty.value) {
        target = await run({ asked: { action, draft: false, publishAt: time ?? null, visibility: opts.visibility.value } })
        // A path says that this save gave the post another slug, and any other target that it closed the post.
        if (saveFailed.value || (target && typeof target !== 'string') || !isCurrentDocument(space, category, target ? opts.slug.value : slug)) return
      }
      target = await run({ action, newTime: time }) ?? target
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

  /** Gives the stored post another address. When that fails it is over: no later save asks for the address. */
  async function renameSlug(newSlug: string) {
    if (!await finishPendingSave()) return
    if (missingReason.value) {
      opts.error.value = i18n.global.t(`editor.tabStrip.missing.${missingReason.value}`)
      return
    }
    const request = { ...draftSave(), renameTo: newSlug }
    if (stateBeforeWait && opts.isDirty.value) return showRefusal(request, stateBeforeWait, storedState())
    await save(request)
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
    saving: busy, isUnsure, endingBlock, saveState, postChanged, refusedByChange, autosaveError, saveStatus, lastSavedAt, canSave, missingReason, hasScheduledDate,
    saveDraft: () => save(opts.savesItself() ? {} : { action: 'draft' }), publish: () => save({ action: 'publish' }),
    schedule: () => save({ action: 'schedule' }), updatePublished: () => save(), saveAutomatically: () => save({ isAutomatic: true }), duplicate, handleDelete, prepareToLeave,
    renameSlug, publishNow: () => release('publish'), scheduleFor: (time: string) => release('schedule', time),
  }
}
