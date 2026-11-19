/**
 * The one check every request of the post page passes. The page holds a post for one author; once that author's
 * session ends, or someone else signs in in the same browser, nothing the page sends may run as another user.
 * While the gate is closed it refuses with `SignedOutError` and sends nothing; a `SignedOutError` from any request
 * closes it. Only the page reopens it, once its own author is signed in again. It does not decide who is signed in.
 */
import { readonly, ref, type InjectionKey } from 'vue'
import { SignedOutError } from '../../api/http-error'

/** Runs `request` unless the page is signed out. */
export type Gate = <T>(request: () => Promise<T>) => Promise<T>
/** A gate that lets every request through, for operations used outside the post page. */
export const openGate: Gate = request => request()

export function createSessionGate() {
  const signedOut = ref(false)
  const run: Gate = async request => {
    if (signedOut.value) throw new SignedOutError()
    try { return await request() } catch (reason) {
      if (reason instanceof SignedOutError) signedOut.value = true
      throw reason
    }
  }
  return { signedOut: readonly(signedOut), run, signOut() { signedOut.value = true }, signIn() { signedOut.value = false } }
}

/** The post page's gate, for the dialogs it opens that load data of their own. */
export const sessionGateKey: InjectionKey<Gate> = Symbol('post page session gate')
