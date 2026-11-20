/**
 * The one check every request of the post page passes. The page holds a post for one author; once that author's
 * session ends, or someone else signs in in the same browser, nothing the page sends may run as another user.
 * While the gate is closed it refuses with the error it closed on and sends nothing; a `SignedOutError` from any
 * request closes it, and the latest one decides the reason. Only the page reopens it, once its own author is signed
 * in again. It does not decide who is signed in.
 */
import { computed, inject, readonly, ref, type InjectionKey } from 'vue'
import { SignedOutError, UserChangedError } from '../../api/http-error'

/** Why the gate is closed: the session ended (`signed_out`), or another user is signed in (`user_changed`). */
export type SignedOutReason = 'signed_out' | 'user_changed'

/** Runs `request` unless the page is signed out. */
export type Gate = <T>(request: () => Promise<T>) => Promise<T>
/** A gate that lets every request through, for callers outside the post page; each passes it explicitly. */
export const openGate: Gate = request => request()

export function createSessionGate() {
  const reason = ref<SignedOutReason | null>(null)
  const run: Gate = async request => {
    if (reason.value) throw reason.value === 'user_changed' ? new UserChangedError() : new SignedOutError()
    try { return await request() } catch (error) {
      if (error instanceof SignedOutError) reason.value = error instanceof UserChangedError ? 'user_changed' : 'signed_out'
      throw error
    }
  }
  return { signedOut: computed(() => reason.value !== null), reason: readonly(reason), run,
    signOut(why: SignedOutReason = 'signed_out') { reason.value = why }, signIn() { reason.value = null } }
}

/** The post page's gate, for the dialogs it opens that load data of their own. */
export const sessionGateKey: InjectionKey<Gate> = Symbol('post page session gate')

/** The gate the post page provides; a component that loads post data without one is a bug, so this throws. */
export function useSessionGate(): Gate {
  const gate = inject(sessionGateKey, undefined)
  if (!gate) throw new Error('No post page session gate was provided')
  return gate
}
