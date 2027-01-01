/**
 * An admin page whose user is no longer the one signed in: another tab signed in as somebody else, and both tabs share
 * the session cookie. The server refuses this tab's requests, since each names the user it was made for. This module
 * then keeps the page and what was typed on it, asks who is signed in now, and opens a window over the page
 * (`OtherUserDialog`). The page works again once its user is signed in again. A page that registers its own user
 * (`expectSignedInUser`) shows its own message and never gets here.
 */
import { computed, onScopeDispose, readonly, ref, watch } from 'vue'
import { isLoad, keepPageOpenWhenSignedOut, namedAppUser, onUserChanged, sentByPage } from '@/api/http-request'
import { isModalDialogOpen } from '@/utils/modal-dialog'
import { forgetTypedText, hasUnsavedWork, noteTyping } from '@/utils/unsaved-work'
import { useAuth, type SignedInUser } from './useAuth'

const blocked = ref(false)
const signedInNow = ref<SignedInUser | 'nobody' | 'unknown'>('unknown')
const windowOpen = ref(false)
/** The window has been open since the first refusal. */
const shown = ref(false)
const changesNotSaved = ref(false)
const reloads = ref(0)

/** A load was refused, so the page lacks data. A change was refused, so the page holds something to save. */
let loadRefused = false, changeRefused = false
/** The window opens once the running lookup has answered. */
let opening = false
let lookups = 0
let letPageClose: (() => void) | undefined

function refused(method: string, path: string): void {
  if (isLoad(method)) loadRefused = true
  // A POST can be a question too, such as a preview; text typed for it counts as unsaved on its own.
  else if (method !== 'POST') changeRefused = true
  if (windowOpen.value) { changesNotSaved.value ||= changeRefused; return }
  // Once closed, the window opens again for what the user does, not for what the page loads by itself.
  if (opening || (blocked.value && (isLoad(method) || sentByPage(method, path)))) return
  if (!blocked.value) { blocked.value = true; letPageClose = keepPageOpenWhenSignedOut() }
  void lookUp(true)
}

async function lookUp(openWindow: boolean): Promise<void> {
  opening ||= openWindow
  const lookup = ++lookups
  const who = await useAuth().whoIsSignedIn()
  if (lookup !== lookups || !blocked.value) return
  if (typeof who === 'object' && who.id === namedAppUser()) { unblock(); return }
  if (who !== 'unknown') signedInNow.value = who
  if (!opening) return
  opening = false
  changesNotSaved.value = changeRefused || hasUnsavedWork()
  windowOpen.value = shown.value = true
}

function unblock(): void {
  // A page without its data opens again, unless that would lose what the user did on it. Only after the window was
  // open: a server that refuses the right user as well would otherwise make the page load over and over.
  const reload = shown.value && loadRefused && !changeRefused && !hasUnsavedWork()
  blocked.value = windowOpen.value = shown.value = opening = loadRefused = changeRefused = false
  signedInNow.value = 'unknown'
  letPageClose?.()
  letPageClose = undefined
  if (reload) reloads.value++
}

function closeWindow(): void {
  windowOpen.value = false
}

function signIn(): void {
  window.open(`${import.meta.env.BASE_URL}login`, '_blank', 'noopener')
}

/** Loads the page again as the user signed in now. The window has already said what is lost, so the browser does not ask again. */
function continueAsSignedIn(): void {
  if (changesNotSaved.value) window.addEventListener('beforeunload', event => event.stopImmediatePropagation(), { capture: true, once: true })
  window.location.reload()
}

/** The router opened another page. */
function pageOpened(): void {
  forgetTypedText()
  changeRefused = changesNotSaved.value = false
  if (blocked.value && !windowOpen.value) void lookUp(true)
}

/** The user of this tab signed out, or the app closes: the next page is not theirs. */
function forget(): void {
  forgetTypedText()
  loadRefused = false
  unblock()
}

/** Starts watching for the whole app; the returned function ends it. */
export function watchForOtherUser(): () => void {
  const stop = onUserChanged(refused)
  const onFocus = () => { if (blocked.value) void lookUp(false) }
  document.addEventListener('input', noteTyping, true)
  window.addEventListener('focus', onFocus)
  window.addEventListener('sakka:logout', forget)
  return () => {
    stop()
    document.removeEventListener('input', noteTyping, true)
    window.removeEventListener('focus', onFocus)
    window.removeEventListener('sakka:logout', forget)
    forget()
  }
}

/** The window was closed, so the page's head says what is wrong, and the page cannot be changed. */
const windowClosed = computed(() => shown.value && !windowOpen.value)

/**
 * `blocked`: the server refuses this page's requests. `signedInNow`: who is signed in instead. `changesNotSaved`: the
 * page held unsaved work when the window opened. `reloads`: a key that changes when the page has to load again.
 */
export function useOtherUser() {
  return {
    blocked: readonly(blocked), signedInNow: readonly(signedInNow), windowOpen: readonly(windowOpen), windowClosed,
    changesNotSaved: readonly(changesNotSaved), reloads: readonly(reloads),
    closeWindow, signIn, continueAsSignedIn, pageOpened,
  }
}

/**
 * Whether the page's controls are disabled: after the window was closed. They stay enabled while a dialog of the page
 * is open, which could not be closed otherwise.
 */
export function usePageReadOnly() {
  const readOnly = ref(false)
  const update = () => { readOnly.value = windowClosed.value && !isModalDialogOpen() }
  const dialogs = new MutationObserver(update)
  watch(windowClosed, () => {
    dialogs.disconnect()
    if (windowClosed.value) dialogs.observe(document.body, { subtree: true, childList: true, attributes: true, attributeFilter: ['open'] })
    update()
  }, { immediate: true, flush: 'post' })
  onScopeDispose(() => dialogs.disconnect())
  return readonly(readOnly)
}
