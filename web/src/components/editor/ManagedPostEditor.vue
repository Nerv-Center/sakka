<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, provide, ref, shallowRef, watch } from 'vue'
import { useAdminTheme } from '../../composables/useAdminTheme'
import { ArticleScopeError, emptyArticle, useVisualPostDocument, type OwnerFailure, type VisualPostDocument } from '../../composables/useVisualPostDocument'
import { usePostPageI18n } from '../../composables/usePostPageI18n'
import { createDocumentPreview } from '../../composables/visual-post/preview'
import { createDocumentActions, type ActionFailure, type ActionNotice, type PublishOptions } from '../../composables/visual-post/actions'
import { createTableRefresh } from '../../composables/visual-post/refresh'
import { createPostMediaOperations } from '../../composables/visual-post/media-operations'
import { createAutomaticSave } from '../../composables/visual-post/automatic-save'
import { createSessionGate, sessionGateKey } from '../../composables/visual-post/session-gate'
import { changedLocation, titleSlug, type AddressInput } from '../../composables/visual-post/address'
import { saveState, type BrowserCopy } from '../../composables/visual-post/header-state'
import { useAuth, type SignedInUser } from '../../composables/useAuth'
import { useEditorPrefs } from '../../composables/useEditorPrefs'
import { discardPostDraft, getLiveComparison, getPostDocument, getPostVersions, movePostDocument, restorePostVersion, type LiveComparison } from '../../api/post-documents'
import type { PostStatus } from '../../api/generated'
import { listTableSources, type ConnectionInfo } from '../../api/table-sources'
import type { LspConfig } from '../../composables/useCodemirror'
import { postDocumentPath } from '../../editor/lspClient'
import { restoreFileDraftSalt } from '../../editor/visual/recovery'
import { documentFile } from '../../editor/visual/document-file'
import type { DocumentDraft, PostEditableMetadata, RawSelection } from '../../editor/visual/document-types'
import type { PostDocumentState, PostLocation, SaveCreationContext, SaveResult } from '../../editor/visual/save-flight'
import { countWords } from '../../utils/word-count'
import { downloadBlob } from '../../utils/download'
import { toErrorMessage } from '../../utils/error'
import { localTimeValue } from '../../utils/publication-date'
import { formatDate, formatDateTime, formatTime } from '../../utils/time-format'
import { HttpError } from '../../api/http-error'
import { expectSignedInUser, keepPageOpenWhenSignedOut } from '../../api/http-request'
import WritingEditor from './WritingEditor.vue'
import ApplyingEditsStatus from './ApplyingEditsStatus.vue'
import ManagedWritingToolbar from './ManagedWritingToolbar.vue'
import ManagedManuscriptHead from './ManagedManuscriptHead.vue'
import ManagedEditorDialog from './ManagedEditorDialog.vue'
import ManagedEditorNotice from './ManagedEditorNotice.vue'
import SignedOutDialog from './SignedOutDialog.vue'
import ManagedArticleSettings from './ManagedArticleSettings.vue'
import ManagedVersionsDialog from './ManagedVersionsDialog.vue'
import PostPageHeader from './PostPageHeader.vue'
import LiveComparisonDialog from './LiveComparisonDialog.vue'
import PublishDialog from './PublishDialog.vue'
import ScheduleDialog from './ScheduleDialog.vue'
import ConfirmModal from '../ui/ConfirmModal.vue'

/**
 * `author` is the name shown for the user the page was opened for, `username` their username.
 * `defaultLicense`: the name of the licence a post without one gets, from the space or the site.
 * `draftSalt`: for a post opened from a file, the salt its `draftSessionId` is derived from (`fileDraftSession`).
 * `scheduleUnseen`: the author has not seen the schedule of `initial`, as after a restore whose answer brought it.
 */
const props = defineProps<{ userId: string; author: string; username: string; space: string; spaceName: string; category: string; categories: { slug: string; name: string }[]; defaultLicense: string;
  draftSessionId: string; draftSalt?: string | null; initial?: PostDocumentState; file?: { location: PostLocation; document: DocumentDraft; sourceHash: string; status?: PostStatus }; visibility?: string; lsp?: { enabled: boolean; projectRootUri: string }; scheduleUnseen?: boolean }>()
const emit = defineEmits<{ back: []; saved: [state: PostDocumentState]; restored: [state: PostDocumentState | undefined, scheduleUnseen?: boolean] }>()
const owner = shallowRef<VisualPostDocument>(), preview = shallowRef<ReturnType<typeof createDocumentPreview>>()
const actions = shallowRef<ReturnType<typeof createDocumentActions>>(), refresh = shallowRef<ReturnType<typeof createTableRefresh>>()
const automatic = shallowRef<ReturnType<typeof createAutomaticSave>>()
const writing = ref<InstanceType<typeof WritingEditor>>()
const { t, dateLocale } = usePostPageI18n()
type PageKey = Parameters<typeof t>[0]
/** A sentence the page itself produced: a locale key, plus the server's own words when it has them. */
type PageMessage = { key: PageKey; detail?: string }
const loading = ref(true), loadError = ref<PageMessage | null>(null), feedback = ref<PageMessage | null>(null), modal = ref<null | 'settings' | 'versions' | 'publish' | 'schedule' | 'unpublish' | 'tableSource' | 'compare'>(null)
/** The slug the author typed for a post never saved; `null` while its address follows the title. */
const typedSlug = ref<string | null>(null), category = ref(props.initial?.location.category ?? props.file?.location.category ?? props.category), dueAt = ref('')
const selectedBinding = ref(''), connections = ref<ConnectionInfo[]>([]), sourceInfoError = ref(''), operationBusy = ref(false), comparison = shallowRef<LiveComparison>()
/** `draft` for View changes; `outside` when the live post changed outside the editor. */
const comparisonMode = ref<'draft' | 'outside'>('draft')
/** The version note of the refused publish that opened the comparison, sent again by Publish my draft; empty otherwise. */
let comparisonNote = ''
const theme = useAdminTheme()
// After a 401 this page shows its own signed-out header and Sign in, so the app does not send it to sign-in.
onBeforeUnmount(keepPageOpenWhenSignedOut())
// Every request names the user this page was opened for, so the server refuses it once another user is signed in.
onBeforeUnmount(expectSignedInUser(props.userId))
const auth = useAuth()
const { pasteMode, load: loadEditorPrefs } = useEditorPrefs()
/**
 * Every request for this post passes the gate. It closes when a request finds the session ended or another user
 * signs in, and opens again only when this page's author is signed in (`signedIn`).
 */
const gate = createSessionGate()
provide(sessionGateKey, gate.run)
const media = createPostMediaOperations({ space: props.space, namePrefix: () => addressSlug.value, gate: gate.run })
const document = computed(() => owner.value?.snapshot.value.document)
/** The document this page opened with when no saved one was given: the file, or a blank post. */
const openedDocument = props.file?.document ?? emptyArticle(props.author, props.visibility)
/** The text and settings the server holds; until the post is first saved, the ones it opened with. */
const lastSaved = computed(() => owner.value?.saved.value?.document ?? openedDocument)
const words = computed(() => countWords(document.value?.body ?? ''))
// A saved article's slug is the one the server stored. A first save sends a slug only when
// the author typed one; otherwise the server derives it from the title and follows the title.
const addressSlug = computed(() => owner.value?.saved.value?.location.slug ?? typedSlug.value ?? props.file?.location.slug ?? titleSlug(document.value?.metadata.title ?? ''))
/** The address Article settings opened with; only a change from it moves the post. */
let openedAddress: AddressInput = { category: '', slug: '' }
/** The taken address last applied in Article settings, shown under its Address field. */
const addressInUse = ref(false)
/** A move of a post with a live copy, waiting for the author's answer in Change address?. */
const pendingMove = shallowRef<{ from: AddressInput; to: AddressInput; metadata: Partial<PostEditableMetadata> }>()
/**
 * A request other than a save runs, or the author is signed out, so an open dialog cannot publish, save or discard
 * until it ends. The status actions wait for a save instead, so only this disables them.
 */
const operationBlocked = computed(() => !!actions.value?.busy.value || !!actions.value?.removing.value || operationBusy.value || signedOut.value)
/** Files still uploading into the text: publishing now would leave them out, and leaving the page stops them. */
const uploading = ref(0)
/** Whether the writing view holds input sent while it waits for a parse. */
const held = ref(false)
const blocked = computed(() => !!owner.value?.busy.value || operationBlocked.value)
/** Publishing and scheduling also wait for uploads, so the published post has every file. */
const publishHeld = computed(() => blocked.value || uploading.value > 0)
/** The session ended or another user signed in: the gate sends nothing until this page's author is back. */
const signedOut = computed(() => gate.signedOut.value)
const signedOutReason = computed(() => gate.reason.value)
/** Who is signed in now, once the page found another user. */
const otherUser = shallowRef<SignedInUser | null>(null)
/** Whether the signed-out dialog is open. It opens when the page signs out, and again when it then finds another user signed in. */
const signedOutDialog = ref(false)
/** The server lacks some of the text in this tab: a change not saved, or a save that got no answer. */
const unsaved = computed(() => !!owner.value && (owner.value.dirty.value || !!owner.value.pendingSave.value))
/** When the draft was last saved, in Unix seconds; null for a post never saved, or opened from its file and not saved since. */
const savedAt = computed(() => owner.value?.saved.value?.status.draftSavedAt ?? null)
const browserCopy = computed<BrowserCopy>(() => {
  const state = owner.value?.storageState.value, at = owner.value?.copiedAt.value
  return state === 'tab_only' ? 'tab_only' : state !== 'not_saved' && at != null ? { at } : 'none'
})
const signedOutState = computed(() => t(signedOutReason.value === 'user_changed' ? 'status.userChanged' : 'status.signedOutShort'))
const unsavedSince = computed(() => savedAt.value !== null ? t('status.notSavedSince', { time: formatTime(savedAt.value, dateLocale.value) })
  : neverSaved.value ? t('status.notSavedYet') : t('status.notSaved'))
const copyStatus = computed(() => {
  const copy = browserCopy.value
  return copy === 'tab_only' ? t('status.copyTabOnly') : copy === 'none' ? t('status.copyNone') : t('status.copyAt', { time: formatTime(copy.at / 1000, dateLocale.value) })
})
function openVersions() { if (!signedOut.value) modal.value = 'versions' }
/** Failures the header shows itself, with Retry or Sign in, stay out of the notice. */
type HeaderFailure = 'unconfirmed' | 'transport' | 'signed_out'
const ownerKeys = { conflict: 'save.conflict', address_in_use: 'save.addressInUse', unresolved: 'save.unresolved', recovery: 'save.recovery', field: 'save.field',
  server: 'save.server' } as const satisfies Record<Exclude<OwnerFailure['code'], HeaderFailure>, PageKey>
/** A live copy changed outside the editor opens the comparison instead of a notice. */
const actionKeys = { pending_save: 'notice.failure.pendingSave', conflict: 'notice.failure.conflict', not_saved: 'notice.failure.notSaved', request_pending: 'notice.failure.requestPending',
  choose_time: 'notice.failure.chooseTime', delete_blocked: 'notice.failure.deleteBlocked', delete_unconfirmed: 'notice.failure.deleteUnconfirmed',
  unpublish_unconfirmed: 'notice.failure.unpublishUnconfirmed', saved_server: 'notice.failure.savedServer',
  server: 'notice.failure.server' } as const satisfies Record<Exclude<ActionFailure['code'], 'live_changed'>, PageKey>
const storageKeys = { tab_only: 'save.storageTabOnly', not_saved: 'save.storageNotSaved', saved_here: 'save.storageSavedHere' } as const
function say(key: PageKey, detail = '') { return t(key, { detail }) }
function failureText(failure: OwnerFailure) {
  return failure.code === 'unconfirmed' || failure.code === 'transport' || failure.code === 'signed_out' ? '' : say(ownerKeys[failure.code], failure.detail)
}
function actionFailureText(failure: ActionFailure) { return failure.code === 'live_changed' ? '' : say(actionKeys[failure.code], failure.detail) }
function noticeText(value: ActionNotice) {
  if (value.action === 'schedule') return value.state === 'scheduled' ? t('notice.schedule.scheduled', { dueAt: formatDateTime(value.dueAt, dateLocale.value) }) : t('notice.schedule.cancelled')
  const state = value.state.replace(/_(\w)/g, (_, letter: string) => letter.toUpperCase())
  return t(`notice.${value.action}.${state}` as 'notice.publish.queued')
}
const error = computed(() => (owner.value?.failure.value ? failureText(owner.value.failure.value) : '') || (actions.value?.failure.value ? actionFailureText(actions.value.failure.value) : '')
  || (feedback.value ? say(feedback.value.key, feedback.value.detail) : ''))
const headerState = computed(() => !owner.value ? 'none' : signedOutReason.value ?? saveState({ saved: !!owner.value.saved.value, dirty: owner.value.dirty.value, busy: owner.value.busy.value,
  pending: !!owner.value.pendingSave.value, failure: owner.value.failure.value }))
/** Restored changes with no save pending can be discarded. A pending save shows Retry in the header instead, because it may have reached the server. */
const restoredChanges = computed(() => !!owner.value?.recovered.value && !owner.value.pendingSave.value)
/** Whether Retry in the notice publishes or schedules anew, because no request is waiting. */
const offersAgain = computed(() => !actions.value?.pending.value && !!actions.value?.failure.value?.retry)
const notice = computed(() => {
  const message = error.value || (actions.value?.notice.value ? noticeText(actions.value.notice.value) : '')
  return { message: message || (restoredChanges.value ? t('notice.restored') : '') || (owner.value?.storageState.value ? t(storageKeys[owner.value.storageState.value]) : ''),
    conflict: !!owner.value?.conflict.value, pending: !!actions.value?.pending.value || (offersAgain.value && !owner.value?.conflict.value),
    retryDisabled: !!(actions.value?.busy.value || owner.value?.busy.value) || (offersAgain.value && publishHeld.value),
    discard: !message && restoredChanges.value, discardDisabled: blocked.value, recovery: owner.value?.recoveryOutcome.value }
})
const binding = computed(() => document.value?.tableSources.find(value => value.id === selectedBinding.value))
const bindingLabel = computed(() => connections.value.find(value => value.id === selectedBinding.value || value.id === binding.value?.connectionId)?.label)
const languageServer = computed<LspConfig>(() => ({ enabled: false, projectRootUri: '', ...props.lsp, space: props.space, documentPath: postDocumentPath(props.space, category.value, owner.value?.saved.value?.location.slug ?? '') }))
const noSelection: RawSelection = { anchor: 0, head: 0, affinity: 'after' }
/** How long leaving waits for saves. */
const SAVE_BEFORE_LEAVING_MS = 3_000
/** One edit session per mount: every save from this editor names it. */
const editSession = crypto.randomUUID()
let active = true
/** Set once the logout goes ahead: nothing is saved or copied to this browser again, and leaving asks nothing. */
const signingOut = ref(false)
function selection() { return writing.value?.selection() ?? noSelection }
async function settled() { await writing.value?.settled() }
function composing() { return !!writing.value?.composing() }
function editMetadata(patch: Partial<PostEditableMetadata>) { owner.value?.editMetadata(patch, selection()) }
function creation(): SaveCreationContext {
  if (props.file && !owner.value?.saved.value) return { category: props.file.location.category, slug: props.file.location.slug, file: { sourceHash: props.file.sourceHash } }
  return typedSlug.value !== null ? { category: category.value, slug: typedSlug.value } : { category: category.value }
}
/** Whether an automatic save may go out: something to save, an address for a new post, and no other request running. Composition is checked when the timer fires. */
const automaticReady = computed(() => {
  const current = owner.value
  if (!current || !actions.value) return false
  const located = !!current.saved.value || (!!current.snapshot.value.document.metadata.title.trim() && !!category.value)
  return located && (current.dirty.value || !!current.pendingSave.value) && !current.recoveredUntouched.value && !current.discarded.value && !current.busy.value && !current.conflict.value
    && !signedOut.value && !operationBusy.value && !actions.value.busy.value && !signingOut.value
})
watch(automaticReady, ready => { if (ready) automatic.value?.resume() })
function missingLocation(action: 'saving' | 'publishing'): PageMessage | null {
  const publishing = action === 'publishing'
  return !document.value?.metadata.title.trim() ? { key: publishing ? 'save.titleBeforePublishing' : 'save.titleBeforeSaving' }
    : !category.value ? { key: publishing ? 'save.categoryBeforePublishing' : 'save.categoryBeforeSaving' } : null
}
const failed = (reason: unknown): PageMessage => ({ key: 'save.server', detail: toErrorMessage(reason) })
/** A save the author asked for: the text and the schedule they had before them. */
type WantedSave = { revision: number; schedule: string | null }
/** The last of them, until it goes out. */
let wanted: WantedSave | undefined
let sending: Promise<void> | undefined
/** Save draft, Ctrl+S and Retry. */
async function save() {
  const current = owner.value
  // Read before any wait: the answer of a running save can bring a schedule the author has not seen.
  const schedule = current?.knownSchedule() ?? null
  await settled()
  // Signed out: only the same author signing back in (`signedIn`) may send this text.
  if (!active || !current || signingOut.value || signedOut.value) return
  wanted = { revision: current.session.snapshot().revision, schedule }
  await sendWanted(current, true)
}
/** `again`: also sends a request that got no answer once more, which `wanted` otherwise waits for. */
function sendWanted(current: VisualPostDocument, again = false) { return sending ??= sendEach(current, again) }
async function sendEach(current: VisualPostDocument, again: boolean) {
  try {
    // First, so that `sending` is set before it ends below.
    await settled()
    let waited = false, acted = false
    if (again && !current.busy.value && current.pendingSave.value) { waited = true; await sendAgain(current) }
    for (; wanted; waited = true) {
      while (current.busy.value || actions.value?.busy.value) {
        waited = true; acted ||= !current.busy.value
        await (current.busy.value ? current.saveEnded() : actionEnded()); await settled()
      }
      // Sent by `signedIn` once the same author is back.
      if (signedOut.value) return
      // Nothing to save after a publish or schedule of this text. A discard or restore that started during the wait replaces it.
      if (!active || signingOut.value || (acted && !current.dirty.value && tookText()) || (waited && operationBlocked.value)) { wanted = undefined; return }
      if (!wanted || current.pendingSave.value) return
      const { revision, schedule } = wanted
      wanted = undefined
      // Text typed since is unfinished: it is saved, but the schedule keeps its text and the page says so.
      await saveExplicitly(current, revision === current.session.snapshot().revision ? schedule : null)
    }
  } finally { sending = undefined }
}
/** Resolves once no publish, schedule or other action is running. */
function actionEnded() {
  return new Promise<void>(resolve => { const stop = watch(() => !!actions.value?.busy.value, busy => { if (!busy) { stop(); resolve() } }, { flush: 'sync' }) })
}
/** Whether the action that just ended published or scheduled the saved text. A failed one can leave an earlier notice. */
function tookText() {
  const done = actions.value?.failure.value ? null : actions.value?.notice.value
  return done?.action === 'publish' || (done?.action === 'schedule' && done.state === 'scheduled')
}
/** `schedule`: the version of the schedule that gets this text. */
async function saveExplicitly(current: VisualPostDocument, schedule: string | null) {
  const missing = missingLocation('saving')
  if (missing) { feedback.value = missing; return }
  feedback.value = null
  const { revision } = current.session.snapshot()
  answered(current, await current.save(creation(), 'explicit', schedule), { revision, schedule })
}
/** Sends the request that got no answer once more. */
async function sendAgain(current: VisualPostDocument) {
  const request = current.pendingSave.value
  feedback.value = null
  const result = await current.retry()
  answered(current, result, request?.mode?.kind === 'explicit' ? { revision: request.requested.revision, schedule: request.mode.expectedScheduleVersion ?? null } : undefined)
  return result
}
/**
 * `explicit`: what an explicit save asked for. When the session had ended, it is wanted again, for `signedIn` to send. A wanted
 * save that asks for no more than a confirmed one is done, and so is one whose request was refused.
 */
function answered(current: VisualPostDocument, result: SaveResult | undefined, explicit?: WantedSave) {
  reportSaved(result)
  if (result?.kind === 'failed' && result.code === 'signed_out' && signedOut.value) wanted ??= explicit
  if (!wanted || !result) return
  if (result.kind !== 'saved' ? result.code !== 'signed_out' && !current.pendingSave.value : explicit?.schedule === wanted.schedule && result.ack.localRevision >= wanted.revision) wanted = undefined
}
/** Sends the request that got no answer once more, then the save the author asked for in the meantime. Returns the last answer. */
async function retrySave(current: VisualPostDocument) {
  const result = await sendAgain(current)
  if (result?.kind !== 'saved' || !wanted) return result
  await sendWanted(current)
  return current.lastResult.value
}
/** Tells the page about a confirmed save, so its address follows the saved post. */
function reportSaved(result: SaveResult | undefined) {
  if (!active || result?.kind !== 'saved' || !owner.value) return
  automatic.value?.saveSucceeded()
  if (owner.value.saved.value && !owner.value.pendingSave.value) emit('saved', owner.value.saved.value)
}
function signIn() { window.open(`${import.meta.env.BASE_URL}login`, '_blank', 'noopener') }
/**
 * Saves the post file in this tab, its settings and body, as the server would store it. When the file cannot be
 * built, the body alone is saved: it is the part nobody can write again from the server's copy.
 */
const downloading = ref(false)
/** Whether the last Download in the open dialog saved the text alone; the dialog says so until it closes. */
const downloadedTextOnly = ref(false)
watch(signedOutDialog, () => { downloadedTextOnly.value = false })
async function downloadFile() {
  const draft = document.value
  // One download at a time: each starts a worker and saves a file.
  if (!draft || downloading.value) return
  downloading.value = true
  let text = draft.body
  let textOnly = false
  try { text = await documentFile(draft) } catch (error) {
    textOnly = true
    console.error('The post file could not be built; saving the body only.', error)
  } finally { downloading.value = false }
  downloadBlob(new Blob([text], { type: 'text/plain;charset=utf-8' }), `${addressSlug.value || 'post'}.typ`)
  downloadedTextOnly.value = textOnly
}
/**
 * Back on the page, possibly after signing in in another tab. Asks who is signed in without changing the
 * app-wide user. Another user signs this page out; once this page's author is signed in again, it resumes saving.
 * A lookup that fails changes nothing, and neither does one answered after a newer lookup started.
 */
let userLookups = 0
async function signedIn() {
  const lookup = ++userLookups
  const user = await auth.currentUser()
  const current = owner.value
  if (!active || !current || !user || lookup !== userLookups) return
  if (user.id !== props.userId) { otherUser.value = user; gate.signOut('user_changed'); return }
  if (!signedOut.value) return
  gate.signIn()
  if (current.failure.value?.code === 'signed_out') current.clearFailure()
  preview.value?.invalidate()
  actions.value?.resumeStatus()
  if (current.pendingSave.value) await retrySave(current)
  else if (wanted) await sendWanted(current)
  else if (current.dirty.value) await automatic.value?.flush()
}
watch(signedOutReason, (reason, before) => {
  if (!reason) { signedOutDialog.value = false; otherUser.value = null; return }
  // A sign-out the author asked for closes the page; a later refusal while signed out changes nothing on screen.
  if (signingOut.value || (before && !(before === 'signed_out' && reason === 'user_changed'))) return
  signedOutDialog.value = true
  // The dialog shows the time of the newest browser copy, and who is signed in when a request found another user.
  void owner.value?.flushRecovery()
  if (reason === 'user_changed' && !otherUser.value) void signedIn()
})
function closeModal() { modal.value = null; pendingMove.value = undefined }
/** The category Article settings shows: the saved post's, which another tab may have changed, else the one chosen here. */
const settingsCategory = computed(() => owner.value?.saved.value?.location.category ?? category.value)
/** The saved post's version counts shown in Article settings; null while they load or when they could not be loaded. */
const versionCounts = ref<{ published: number; drafts: number } | null>(null)
let versionCountsRequest = 0
function openSettings() {
  openedAddress = { category: settingsCategory.value, slug: addressSlug.value }; addressInUse.value = false; pendingMove.value = undefined; modal.value = 'settings'
  void loadVersionCounts()
}
async function loadVersionCounts() {
  const request = ++versionCountsRequest, postId = owner.value?.saved.value?.postId
  versionCounts.value = null
  if (!postId || signedOut.value) return
  try {
    const versions = await gate.run(() => getPostVersions(postId))
    if (active && request === versionCountsRequest) versionCounts.value = { published: versions.publishedTotal, drafts: versions.drafts.length }
  } catch { /* The row keeps Open without the counts. */ }
}
/** Whether the post has the title and category publishing needs; says which is missing otherwise. */
async function readyToPublish() {
  await settled(); if (!active || !actions.value || uploading.value > 0) return false
  const missing = missingLocation('publishing')
  feedback.value = missing
  return !missing
}
function reportPublished() { if (active && owner.value?.saved.value && !owner.value.pendingSave.value) emit('saved', owner.value.saved.value) }
/**
 * The live version the author saw: the saved record's, or the file's status before this editor first saved the post.
 * Never one read after that save, which would name the server's current version and skip the check.
 */
function seenLiveVersion(): number | null {
  if (!published.value) return null
  const saved = owner.value?.saved.value
  return (saved ? saved.liveVersion : props.file?.status?.live?.version) ?? null
}
/** The last publish or schedule, for Retry when the page has to start it anew. */
let again: (() => Promise<void>) | undefined
/** Retry in the notice: sends a request that got no answer once more, or starts a refused publish or schedule anew. */
async function retryAction() {
  const current = actions.value
  if (!current) return
  if (current.pending.value) { await current.retry(); return }
  current.failure.value = null
  await again?.()
}
/**
 * Publishes the saved draft. `expectedLiveVersion` is read once the post is ready, so the server refuses it when the
 * live post changed meanwhile, and that change opens beside the draft. `null` sends no live version.
 */
async function publish(note: string, expectedLiveVersion: () => number | null) {
  again = () => publish(note, expectedLiveVersion)
  if (!await readyToPublish() || !actions.value) return
  modal.value = null
  const expected = expectedLiveVersion()
  const options: PublishOptions = { ...(note.trim() ? { note } : {}), ...(expected !== null ? { expectedLiveVersion: expected } : {}) }
  await actions.value.publish(options)
  reportPublished()
  if (!active) return
  if (actions.value.failure.value?.code === 'live_changed') await liveChanged(note)
}
/**
 * A refusal because the live post changed: reload its status, so the next request names the new live version, then show the change.
 * `note` is the refused publish's version note, kept with the comparison.
 */
async function liveChanged(note = '') {
  const current = owner.value, saved = current?.saved.value
  if (!current || !saved) return
  try { current.updateStatus(await gate.run(() => getPostDocument(saved.postId))) }
  catch (reason) { if (active) feedback.value = failed(reason) }
  if (active) await compare('outside', note)
}
/** The version of the schedule when the dialog opened. A later one has a time the author has not seen. */
let replacedSchedule: string | null = null
/** Opens the schedule dialog, with the time of a blocked schedule while that is still to come. */
function openSchedule() {
  const stored = owner.value?.saved.value?.schedule, planned = stored && stored.state !== 'cancelled' ? stored : null
  const time = planned?.dueAt ?? postStatus.value?.scheduledFor ?? ''
  if (planned ? planned.state === 'blocked' : postStatus.value?.state === 'scheduleBlocked') dueAt.value = new Date(time) > new Date() ? localTimeValue(time) : ''
  replacedSchedule = stored?.version ?? null
  modal.value = 'schedule'
}
async function schedule() {
  again = schedule
  if (!await readyToPublish() || !actions.value) return
  modal.value = null
  await actions.value.schedule(dueAt.value, replacedSchedule)
  reportPublished()
}
/** The primary button: a live post changed outside the editor shows that change before anything is published. */
function startPublish() {
  if (postStatus.value?.liveChanged) void compare('outside')
  else modal.value = 'publish'
}
/** Publish in the comparison: the publish dialog for the draft's changes, or the draft over the outside change with the comparison's note. */
function publishFromComparison() {
  if (comparisonMode.value === 'draft') { modal.value = 'publish'; return }
  const shown = comparison.value?.liveVersion ?? null
  void publish(comparisonNote, () => shown)
}
/** Opens the Unpublish confirmation for a published post; refused while another request runs or the author is signed out. */
function confirmUnpublish() { if (published.value && owner.value?.saved.value && !blocked.value) modal.value = 'unpublish' }
async function unpublish() {
  if (blocked.value) return
  const version = owner.value?.saved.value?.liveVersion
  closeModal()
  if (!active || !actions.value || typeof version !== 'number') return
  await actions.value.unpublish(version)
  if (active && actions.value.failure.value?.code === 'live_changed') await liveChanged()
}
/**
 * Done in Article settings. An address the author did not edit stays as it is. A post never saved takes the typed
 * address on its first save, a saved post moves at once, and a post with a live copy asks first. The other settings
 * apply only once a move succeeded, so a move that fails changes nothing.
 */
async function applySettings(value: { location: AddressInput; metadata: Partial<PostEditableMetadata> }) {
  if (!owner.value) return
  addressInUse.value = false
  const current = owner.value.saved.value?.location ?? props.file?.location
  let changed = changedLocation(openedAddress, value.location)
  // A post with an address keeps its slug when the field is left blank; a post never saved follows its title again.
  if (changed && current && !changed.slug) changed = changedLocation(openedAddress, { category: changed.category, slug: openedAddress.slug })
  if (changed && current && liveCopy.value) { pendingMove.value = { from: { category: current.category, slug: current.slug }, to: changed, metadata: value.metadata }; return }
  if (changed && current) { if (!await move(changed)) return }
  else if (changed) {
    if (changed.slug !== openedAddress.slug) typedSlug.value = changed.slug || null
    if (changed.category !== openedAddress.category) category.value = changed.category
  }
  editMetadata(value.metadata)
  closeModal()
}
/** Move post in Change address?: moves the post, then applies the other settings. Article settings stays open unless the move succeeded. */
async function confirmMove() {
  const pending = pendingMove.value
  if (!pending || blocked.value) return
  const moved = await move(pending.to)
  pendingMove.value = undefined
  if (!moved) return
  editMetadata(pending.metadata)
  closeModal()
}
const isAddressInUse = (reason: unknown) => reason instanceof HttpError && reason.status === 409 && reason.code === 'address_in_use'
/**
 * Moves the post to `to`, saving it first when the server does not hold the text on screen. A move refused because
 * `to` is taken shows under the Address field; a refused save shows its own notice.
 */
async function move(to: AddressInput): Promise<boolean> {
  const current = owner.value
  if (!current) return false
  operationBusy.value = true
  try {
    if (current.pendingSave.value || current.conflict.value) { feedback.value = { key: 'save.pendingBeforeMove' }; return false }
    if (!current.saved.value || current.dirty.value) {
      const result = await current.save(creation())
      if (result?.kind !== 'saved') return false
    }
    const saved = current.saved.value!
    const result = await gate.run(() => movePostDocument(saved.postId, saved.draftRevision, to.category, to.slug))
    if (!active) return false
    if (!await current.resolveConflict(result)) { feedback.value = { key: 'save.moved' }; return false }
    category.value = to.category
    emit('saved', result)
    return true
  } catch (reason) {
    if (isAddressInUse(reason)) addressInUse.value = true
    else feedback.value = failed(reason)
    return false
  } finally { operationBusy.value = false }
}
/** A restore that ends with a notice closes Versions, which would otherwise hide it. */
function restoreNotice(message: PageMessage) {
  feedback.value = message
  if (modal.value === 'versions') closeModal()
}
/** Has the page opened anew on `latest`. A schedule the author has not seen, or was told about just now, counts as unseen there. */
function reopen(current: VisualPostDocument, latest: PostDocumentState | undefined) {
  const version = latest?.schedule?.version
  emit('restored', latest, version !== undefined && (current.missedSchedule.value || version !== current.knownSchedule()))
}
async function restore(source: { publishedVersion: number } | { draftSlot: number }) {
  await settled()
  const current = owner.value, saved = current?.saved.value
  if (!current || !saved || current.pendingSave.value || !window.confirm(t('confirm.restore'))) return
  operationBusy.value = true
  const localRevision = current.snapshot.value.revision
  try {
    const result = await gate.run(() => restorePostVersion(saved.postId, saved.draftRevision, source, current.knownSchedule() ?? undefined))
    if (!active) return
    if (current.snapshot.value.revision !== localRevision) { restoreNotice({ key: 'save.restoredKeptLocal' }); return }
    if (!await current.resolveConflict(result)) { restoreNotice({ key: 'save.restoredReopen' }); return }
    await settled()
    if (!active || owner.value !== current) return
    if (current.snapshot.value.revision !== localRevision) { restoreNotice({ key: 'save.restoredKeptLocal' }); return }
    if (!await current.discardRecovery(localRevision)) { restoreNotice({ key: 'save.restoredRecoveryKept' }); return }
    await settled()
    if (!active || owner.value !== current) return
    if (current.snapshot.value.revision !== localRevision || composing()) {
      // The local text stays, so its browser copy and automatic save come back.
      current.keepDiscarded()
      await current.flushRecovery()
      restoreNotice({ key: 'save.restoredKeptLocal' })
      return
    }
    reopen(current, result)
  } catch (reason) { restoreNotice(failed(reason)) }
  finally { operationBusy.value = false }
}
/** Drops the restored changes and opens the last saved draft, or a new draft for a post that was never saved. */
async function discardRestored() {
  const current = owner.value
  if (!active || !current || blocked.value || current.pendingSave.value) return
  // Busy before waiting for the editor, so an automatic save cannot start in between.
  operationBusy.value = true
  try {
    await settled()
    if (!active || owner.value !== current) return
    // Stores the newest text, or removes the copy when the text is back to the saved draft.
    await current.flushRecovery()
    if (!active || owner.value !== current) return
    // Refused when typing arrived meanwhile or storage failed; the notice stays, with any storage error.
    if (current.dirty.value && !await current.discardRecovery(current.session.snapshot().revision)) return
    const saved = current.saved.value
    const latest = saved ? await gate.run(() => getPostDocument(saved.postId)) : undefined
    if (!active || owner.value !== current) return
    reopen(current, latest)
  } catch (reason) { feedback.value = failed(reason) }
  finally { operationBusy.value = false }
}
/** Opens a newer saved draft, unless text here is not saved: then the author chooses, as after a save that found one. */
async function openReplaced(latest: PostDocumentState) {
  await settled()
  const current = owner.value
  if (!active || !current) return
  if (current.dirty.value || current.pendingSave.value || composing()) { current.conflict.value = true; current.failure.value = { code: 'conflict' }; return }
  reopen(current, latest)
}
async function resolveConflict() {
  const current = owner.value
  if (!current?.saved.value || !window.confirm(t('confirm.keep'))) return
  const postId = current.saved.value.postId
  try { await current.resolveConflict(await gate.run(() => getPostDocument(postId))) }
  catch (reason) { feedback.value = failed(reason) }
}
async function remove() {
  await settled()
  if (!active || !owner.value?.saved.value || !actions.value) return
  if (!window.confirm(t(owner.value.dirty.value ? 'confirm.deleteUnsaved' : 'confirm.delete'))) return
  closeModal(); await actions.value.remove()
}
watch(() => actions.value?.removed.value, removed => { if (active && removed) emit('back') })
async function tableSource(id: string) {
  selectedBinding.value = id; modal.value = 'tableSource'; sourceInfoError.value = ''
  if (signedOut.value) return
  try { const values = await gate.run(() => listTableSources(props.space)); if (active) connections.value = values }
  catch (reason) { if (active) sourceInfoError.value = toErrorMessage(reason) }
}
/** A post that has never reached the server: no saved state, and not opened from a file. */
const neverSaved = computed(() => !!owner.value && !owner.value.saved.value && !props.file)
/** What the header shows: nothing for a new post, the file's state until its first save, then the saved state. */
const postStatus = computed(() => owner.value?.saved.value?.status ?? (owner.value ? props.file?.status : undefined))
const published = computed(() => postStatus.value?.state === 'published')
/** The live version whose outside change the author dismissed; held for this page only, so a reload shows the notice again. */
const dismissedLiveVersion = ref<number | null>(null)
/** Says when the live post was changed outside the editor, until the author dismisses that live version. */
const outsideChange = computed(() => {
  const status = postStatus.value, live = status?.live
  if (!status?.liveChanged || !live || live.version === dismissedLiveVersion.value) return ''
  return t('notice.outside', { date: formatDate(live.publishedAt, dateLocale.value), time: formatTime(live.publishedAt, dateLocale.value) })
})
function dismissOutsideChange() { dismissedLiveVersion.value = postStatus.value?.live?.version ?? null }
/** Readers can reach the post at its address: published, or scheduled with an earlier version still live. */
const liveCopy = computed(() => published.value || (postStatus.value?.state === 'scheduled'
  && (owner.value?.saved.value ? owner.value.saved.value.liveVersion : props.file?.status?.live?.version) != null))
/** A published post with nothing new in its draft has nothing to publish. */
const nothingToPublish = computed(() => published.value && !postStatus.value?.draftDiffers && !owner.value?.dirty.value)
/**
 * Why Save draft does nothing right now, for the header tooltip. Empty when it works, and when the header's own
 * state (signed out, no draft loaded) already says so.
 */
const saveReason = computed(() => {
  if (signedOut.value || !owner.value) return ''
  if (owner.value.busy.value) return t('status.saving')
  return operationBlocked.value ? t('header.reasonBusy') : ''
})
/** Why the publish button does nothing right now: the save reasons, then uploads, then nothing new to publish. */
const publishReason = computed(() => saveReason.value
  || (!owner.value || signedOut.value ? '' : uploading.value > 0 ? t('header.reasonUploads', uploading.value) : nothingToPublish.value ? t('header.reasonNoChanges') : ''))
const isConflict = (reason: unknown) => reason instanceof HttpError && reason.code === 'conflict'
/**
 * Opens the draft beside the live post. Sends the waiting change first, without adding a version, so "Your draft"
 * is the text on screen. A failed save still opens what the server has. `note` goes with the comparison it opens.
 */
async function compare(mode: 'draft' | 'outside', note = '') {
  const current = owner.value
  if (!active || !current || operationBlocked.value || (!current.saved.value && !props.file)) return
  await settled(); await current.saveEnded()
  if (!active || owner.value !== current || operationBlocked.value) return
  // A post opened from its file has no saved record to compare until this editor saves it.
  if (!current.saved.value) await save()
  else if (current.pendingSave.value) await retrySave(current)
  else if (automaticReady.value && !composing()) await automatic.value?.flush()
  const saved = current.saved.value
  if (!active || owner.value !== current || !saved) return
  try { const value = await gate.run(() => getLiveComparison(saved.postId)); if (active) { comparison.value = value; comparisonMode.value = mode; comparisonNote = note; modal.value = 'compare' } }
  catch (reason) { if (active) feedback.value = failed(reason) }
}
/** Saves unsaved text first, so the discard applies to the draft on screen, then opens the live text. */
async function discardChanges() {
  const current = owner.value
  if (!active || !current || operationBlocked.value) return
  operationBusy.value = true
  try {
    await settled(); await current.saveEnded()
    if (!active || owner.value !== current) return
    if (current.dirty.value || current.pendingSave.value) {
      await (current.pendingSave.value ? retrySave(current) : saveExplicitly(current, null))
      if (!active || owner.value !== current || current.dirty.value || current.pendingSave.value) return
    }
    const saved = current.saved.value
    if (!saved) return
    const result = await gate.run(() => discardPostDraft(saved.postId, saved.draftRevision))
    if (!active || owner.value !== current) return
    await settled()
    // The author asked for the live text, so text typed while the discard ran goes too: its browser copy is
    // written at the current revision and removed, and the page reopens on the live text.
    await current.flushRecovery()
    await current.discardRecovery(current.session.snapshot().revision)
    if (!active || owner.value !== current) return
    closeModal()
    reopen(current, result)
  } catch (reason) {
    if (!active) return
    // The comparison would hide the reason.
    closeModal()
    feedback.value = isConflict(reason) ? { key: 'notice.failure.conflict' } : failed(reason)
  }
  finally { operationBusy.value = false }
}
/** A question asked before the page goes; one at a time, and a check made while it is open shares its answer. */
type Question = { kind: 'leave' | 'signOut'; resolve: (go: boolean | PromiseLike<boolean>) => void }
const questionKeys = {
  leave: { title: 'leave.untitledTitle', name: 'leave.untitledName', text: 'leave.untitledText', go: 'leave.leave' },
  signOut: { title: 'signOut.title', name: 'signOut.name', text: 'signOut.text', go: 'signOut.signOut' },
} as const satisfies Record<Question['kind'], Record<string, PageKey>>
/** The open question; set only while its dialog is open. */
const question = shallowRef<Question>()
let pendingAnswer: Promise<boolean> | undefined
/** A new post with text and no title, which no save can take, so leaving would lose the text. A pending save may have reached the server. */
function untitledText(current: VisualPostDocument) {
  const { metadata, body } = current.snapshot.value.document
  return neverSaved.value && !current.pendingSave.value && !metadata.title.trim() && (!!body.trim() || !!metadata.summary.trim() || metadata.tags.length > 0)
}
function ask(kind: Question['kind']): Promise<boolean> {
  pendingAnswer ??= new Promise<boolean>(resolve => { question.value = { kind, resolve } }).finally(() => { pendingAnswer = undefined })
  return pendingAnswer
}
/** Leave drops the browser copy; leaving goes ahead even when the copy could not be removed. Sign out only answers: the logout may still be refused. */
async function answer(go: boolean) {
  const open = question.value, current = owner.value
  if (!open) return
  question.value = undefined
  if (go && current && open.kind === 'leave') {
    // Stores the newest text first, so the removal matches the stored copy's revision.
    await current.flushRecovery()
    await current.discardRecovery(current.session.snapshot().revision).catch(() => false)
  }
  open.resolve(go)
}
/** The logout goes ahead and will clear every browser copy: stop writing them, and stop saving. */
function stopForSignOut() { owner.value?.stopRecovery(); signingOut.value = true }
/**
 * Waits for the save the author asked for and then for `rest`, which saves what is left, but not for a server that does not
 * answer: the browser copy holds the text.
 */
async function savedBeforeLeaving(rest: () => Promise<unknown> | undefined) {
  await settled()
  const saves = async () => { await sending; await rest() }
  let timer: ReturnType<typeof setTimeout> | undefined
  try { await Promise.race([saves(), new Promise(resolve => { timer = setTimeout(resolve, SAVE_BEFORE_LEAVING_MS) })]) }
  finally { clearTimeout(timer) }
}
async function canLeave() {
  if (signingOut.value) return true
  if (pendingAnswer) return pendingAnswer
  await savedBeforeLeaving(() => automaticReady.value && !composing() ? automatic.value?.flush() : undefined)
  if (!owner.value || signingOut.value) return true
  if (pendingAnswer || untitledText(owner.value)) return ask('leave')
  const result = await owner.value.flushRecovery()
  return (result.saved && owner.value.recoveryCurrent.value) || !owner.value.dirty.value || window.confirm(t('leave.confirm'))
}
/**
 * Sign-out clears every browser copy, so changes the server does not hold would be lost: they are saved
 * first when they can be, and the author is asked otherwise. Copies stop only in `stopForSignOut`.
 */
async function canSignOut() {
  if (signingOut.value) return true
  if (pendingAnswer) return pendingAnswer
  const current = owner.value
  await savedBeforeLeaving(() => !current || !automaticReady.value || composing() ? undefined
    : current.pendingSave.value ? retrySave(current) : current.dirty.value ? automatic.value?.flush() : undefined)
  if (signingOut.value) return true
  if (pendingAnswer) return pendingAnswer
  return current && (current.dirty.value || current.pendingSave.value) ? ask('signOut') : true
}
function beforeUnload(event: BeforeUnloadEvent) {
  const current = owner.value
  if (!current) return
  const dirty = current.dirty.value
  if ((dirty && neverSaved.value) || current.pendingSave.value || headerState.value === 'failed' || (dirty && !current.recoveryCurrent.value) || uploading.value > 0) { event.preventDefault(); event.returnValue = '' }
}
/** Before the source editor, whose own Ctrl+S would save once more, and again and again while the keys are held. */
function keyboard(event: KeyboardEvent) {
  if (!(event.ctrlKey || event.metaKey) || event.key.toLowerCase() !== 's') return
  event.preventDefault(); event.stopPropagation()
  if (!event.repeat) void save()
}
onMounted(async () => {
  void loadEditorPrefs()
  try {
    const current = await useVisualPostDocument({ userId: props.userId, editSession, space: props.space,
      target: props.initial ? { kind: 'post', postId: props.initial.postId } : { kind: 'draft', draftSessionId: props.draftSessionId },
      initial: props.initial, scheduleUnseen: props.scheduleUnseen, document: openedDocument, gate: gate.run,
      // A sign-out in another tab removes the salt; each copy written puts it back, so this post finds the copy when it is opened again.
      restoreCopyKey: !props.initial && props.draftSalt ? () => restoreFileDraftSalt(props.userId, props.draftSalt!) : undefined })
    // Sign-out went ahead while this owner was opening: it must not write the copy it restored.
    if (signingOut.value) current.stopRecovery()
    if (!active) { await current.dispose(); return }
    owner.value = current
    const pending = current.pendingSave.value
    if (pending?.creation) { typedSlug.value = pending.creation.slug ?? null; category.value = pending.creation.category }
    preview.value = createDocumentPreview({ session: current.session, space: props.space, target: () => current.target.value, page: true, category: () => category.value,
      allowed: () => !signedOut.value, gate: gate.run })
    actions.value = createDocumentActions(current, creation, { gate: gate.run }, {
      onSucceeded: postId => gate.run(() => getPostDocument(postId)).then(current.updateStatus), onReplaced: openReplaced })
    automatic.value = createAutomaticSave({ session: current.session, ready: () => automaticReady.value && !composing(), pending: () => !!current.pendingSave.value,
      save: async () => { const result = await current.save(creation(), 'automatic'); reportSaved(result); return result },
      retry: () => retrySave(current) })
    refresh.value = createTableRefresh({ session: current.session, space: props.space, target: () => current.target.value, selection, composing, gate: gate.run })
    window.addEventListener('beforeunload', beforeUnload)
    window.addEventListener('focus', signedIn)
  } catch (reason) { if (active) loadError.value = reason instanceof ArticleScopeError ? { key: 'save.scopeChanged' } : failed(reason) }
  finally { if (active) loading.value = false }
})
onBeforeUnmount(() => {
  active = false; automatic.value?.dispose(); preview.value?.dispose(); refresh.value?.dispose(); actions.value?.dispose()
  const closed = Promise.resolve(owner.value?.dispose()).catch(() => {})
  // An open question is answered once the last copy is written, so a logout waiting on it clears that copy too.
  question.value?.resolve(closed.then(() => true))
  window.removeEventListener('beforeunload', beforeUnload); window.removeEventListener('focus', signedIn)
})
defineExpose({ canLeave, canSignOut, stopForSignOut, confirmUnpublish, owner })
</script>

<template>
  <main class="managed-editor" :class="{ 'signed-out': signedOut }" @keydown.capture="keyboard">
    <aside class="managed-rail" :aria-label="t('header.navigation')">
      <span class="rail-logo" role="img" aria-label="Sakka">さ</span>
      <button :aria-label="t('header.posts')" :title="t('header.posts')" @click="emit('back')"><span class="i-carbon-document" aria-hidden="true"></span></button>
      <button class="active" :aria-label="t('header.editor')" :title="t('header.editor')" @click="closeModal"><span class="i-carbon-edit" aria-hidden="true"></span></button>
      <span class="rail-rule"></span>
      <button :aria-label="t('header.articleSettings')" :title="t('header.articleSettings')" :disabled="!owner" @click="openSettings"><span class="i-carbon-settings-adjust" aria-hidden="true"></span></button>
      <button :aria-label="t('header.changeTheme')" :title="t('header.changeTheme')" @click="theme.setMode(theme.resolvedMode.value === 'dark' ? 'light' : 'dark')"><span class="i-carbon-contrast" aria-hidden="true"></span></button>
      <span class="rail-spacer"></span><span class="author-avatar" :class="{ 'signed-out': signedOut }" :aria-label="author" :title="signedOut ? signedOutState : author">{{ author.charAt(0).toUpperCase() }}<span v-if="signedOut" class="author-badge" aria-hidden="true"><span class="i-carbon-locked"></span></span></span>
    </aside>
    <section class="managed-shell">
      <PostPageHeader :space-name="spaceName" :save-state="headerState" :primary-label="published ? 'publish_changes' : 'publish_now'" :save-reason="saveReason" :publish-reason="publishReason" :unavailable="!owner"
        :status="postStatus" :status-busy="operationBlocked" opens-signed-out-dialog @show-signed-out="signedOutDialog = true" @save="save()" @retry="save()" @sign-in="signIn" @publish="startPublish" @view-changes="compare('draft')" @discard-changes="discardChanges" />
      <WritingEditor v-if="!loading && !loadError && owner && document && preview" ref="writing" :session="owner.session" :preview="preview" :media="media" :lsp="languageServer" :table-refresh-states="refresh?.states.value" :paste-mode="pasteMode" @save="save()" @pending-uploads="count => uploading = count" @held="value => held = value" @request-table-refresh="id => refresh?.refresh(id)" @request-table-source="tableSource">
        <template #notices>
          <ManagedEditorNotice v-bind="notice" @versions="openVersions" @keep="resolveConflict" @retry="retryAction" @discard="discardRestored" />
          <div v-if="owner.missedSchedule.value" class="editor-notice" role="status"><span>{{ t('save.scheduledWithoutChanges') }}</span></div>
          <div v-if="outsideChange" class="editor-notice" role="status">
            <span>{{ outsideChange }}</span><button :disabled="operationBlocked" @click="compare('outside')">{{ t('notice.showChanges') }}</button><button @click="dismissOutsideChange">{{ t('notice.dismiss') }}</button>
          </div>
        </template>
        <template #head>
          <ManagedManuscriptHead :metadata="document.metadata" :category="category" :reading-minutes="Math.max(1, Math.ceil(words / 200))" @edit="editMetadata" @settings="openSettings" @history="$event ? writing?.redo() : writing?.undo()" @body="writing?.focus('start')" />
        </template>
      </WritingEditor>
      <template v-else>
        <ManagedWritingToolbar mode="visual" :disabled="true" />
        <ManagedEditorNotice v-bind="notice" @versions="openVersions" @keep="resolveConflict" @retry="retryAction" @discard="discardRestored" />
        <div v-if="loading" class="loading-document" aria-busy="true"><p role="status">{{ t('status.loading') }}</p><div class="skeleton title"></div><div class="skeleton"></div><div class="skeleton"></div></div>
        <p v-else-if="loadError" class="loading-document" role="alert">{{ say(loadError.key, loadError.detail) }}</p>
      </template>
      <footer class="editor-status"><template v-if="signedOut && unsaved"><span class="signed-out-unsaved"><span class="i-carbon-warning" aria-hidden="true"></span>{{ unsavedSince }}</span><span>{{ copyStatus }}</span></template><ApplyingEditsStatus :held="held" /><span>{{ t('status.wordCount', words) }}</span><span class="editor-format">{{ t('status.format') }}</span><button v-if="owner?.saved.value" :disabled="signedOut" @click="openVersions">{{ t('status.versions') }}</button></footer>
    </section>
    <ManagedArticleSettings v-if="modal === 'settings' && document && owner" :metadata="document.metadata" :slug="addressSlug" :category="settingsCategory" :categories="categories" :schedule="owner.saved.value?.schedule ?? null" :saved="!!owner.saved.value" :busy="blocked"
      :status="postStatus ?? null" :version-counts="versionCounts" :media="media" :default-license="defaultLicense" :space="space"
      :address-in-use="addressInUse" @address-edited="addressInUse = false" @close="closeModal" @apply="applySettings" @schedule="openSchedule" @cancel-schedule="actions?.cancelSchedule()" @versions="openVersions" @unpublish="confirmUnpublish" @delete="remove" />
    <ManagedEditorDialog v-if="modal === 'settings' && pendingMove" :title="t('address.title')" :close-label="t('dialog.close', { title: t('address.name') })" @close="pendingMove = undefined">
      <dl class="address-change"><div><dt>{{ t('address.current') }}</dt><dd>/{{ pendingMove.from.category }}/{{ pendingMove.from.slug }}</dd></div><div><dt>{{ t('address.new') }}</dt><dd>/{{ pendingMove.to.category }}/{{ pendingMove.to.slug }}</dd></div></dl>
      <div class="modal-actions"><button @click="pendingMove = undefined">{{ t('address.cancel') }}</button><button class="primary" :disabled="blocked" @click="confirmMove">{{ t('address.move') }}</button></div>
    </ManagedEditorDialog>
    <ManagedVersionsDialog v-if="modal === 'versions' && owner?.saved.value && !signedOut" :post-id="owner.saved.value.postId" :space="space" :schedule="owner.saved.value.schedule" :busy="blocked" @close="closeModal" @restore="restore" />
    <PublishDialog v-if="modal === 'publish'" :title="published ? t('publish.changesTitle') : t('publish.publishTitle')" :post-title="document?.metadata.title || t('publish.untitled')"
      :audience="published ? undefined : { space: spaceName, visibility: document?.metadata.visibility ?? '' }" :busy="publishHeld" @close="closeModal" @publish="note => publish(note, seenLiveVersion)" />
    <ScheduleDialog v-if="modal === 'schedule'" v-model="dueAt" kind="article" :post-title="document?.metadata.title ?? ''" :space="spaceName" :visibility="document?.metadata.visibility ?? ''" :busy="publishHeld" @close="closeModal" @schedule="schedule" />
    <ConfirmModal v-if="modal === 'unpublish'" :title="t('unpublish.title')" :message="t('unpublish.message')" :confirm-label="t('unpublish.confirm')" :cancel-label="t('publish.cancel')" variant="danger" :loading="blocked" @cancel="closeModal" @confirm="unpublish" />
    <ManagedEditorDialog v-if="modal === 'tableSource'" :title="t('publish.tableSourceTitle')" :close-label="t('dialog.close', { title: t('publish.tableSourceTitle').toLowerCase() })" @close="closeModal"><p v-if="sourceInfoError" class="field-error">{{ sourceInfoError }}</p><dl v-if="binding"><div><dt>{{ t('publish.source') }}</dt><dd>{{ bindingLabel || t('publish.unavailableSource') }}</dd></div><div><dt>{{ t('publish.status') }}</dt><dd>{{ binding.resolution === 'linked' ? t('publish.linked') : t('publish.unresolved') }}</dd></div><div><dt>{{ t('publish.updatedAt') }}</dt><dd>{{ formatDateTime(binding.snapshot.fetchedAt, dateLocale) }}</dd></div></dl><div class="modal-actions"><button class="primary" @click="closeModal">{{ t('publish.done') }}</button></div></ManagedEditorDialog>
    <LiveComparisonDialog v-if="modal === 'compare' && comparison" :comparison="comparison" :mode="comparisonMode" :busy="blocked" :publish-busy="publishHeld" @close="closeModal" @discard="discardChanges" @publish="publishFromComparison" />
    <SignedOutDialog v-if="signedOutDialog && signedOutReason && owner && document" :reason="signedOutReason" :account="{ name: author, username }" :other="otherUser"
      :before="lastSaved.body" :after="document.body" :unsaved="unsaved" :saved-at="savedAt" :never-saved="neverSaved" :copy="browserCopy"
      :before-metadata="lastSaved.metadata" :after-metadata="document.metadata" :default-license="defaultLicense" :downloading="downloading" :text-only="downloadedTextOnly"
      @close="signedOutDialog = false" @sign-in="signIn" @download="downloadFile" />
    <ManagedEditorDialog v-if="question" :title="t(questionKeys[question.kind].title)" :close-label="t('dialog.close', { title: t(questionKeys[question.kind].name) })" @close="answer(false)">
      <p>{{ t(questionKeys[question.kind].text) }}</p>
      <div class="modal-actions"><button @click="answer(true)">{{ t(questionKeys[question.kind].go) }}</button><button class="primary" @click="answer(false)">{{ t('leave.stay') }}</button></div>
    </ManagedEditorDialog>
  </main>
</template>
<style src="./managed-editor.css"></style>
