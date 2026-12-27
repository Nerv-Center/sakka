/**
 * What the post page header says about saving. A save with no answer and an ended session
 * (or another user signed in) are the states the header itself offers a way out of (Retry,
 * Sign in); every other refusal shows as unsaved changes, with its reason in the page notice.
 */
import type { OwnerFailure } from '../useVisualPostDocument'

/** `none` is the page before its document has loaded; `user_changed` is signed out because another user signed in. */
export type SaveState = 'none' | 'not_saved' | 'saving' | 'saved' | 'failed' | 'signed_out' | 'user_changed'

/** The copy of the post text in this browser: the time it was last written, kept only in this tab's memory, or none. */
export type BrowserCopy = { at: number } | 'tab_only' | 'none'

/** `conflict`: the server has a newer draft than the text on the page, which is then not what is saved. */
export function saveState(input: { saved: boolean; dirty: boolean; conflict: boolean; busy: boolean; pending: boolean; failure: OwnerFailure | null }): SaveState {
  const code = input.failure?.code
  if (code === 'signed_out') return 'signed_out'
  if (input.busy) return 'saving'
  if (input.pending || code === 'unconfirmed' || code === 'transport') return 'failed'
  if (input.dirty || !input.saved || input.conflict) return 'not_saved'
  return 'saved'
}
