/**
 * ManagedPostEditor, over random sequences of typing, signing out and in from another tab, returning to the tab
 * and reloading: the page sends nothing once it knows it is signed out, the browser keeps a copy of every change
 * the server does not have, and once the author is back the server ends with the text in the tab.
 */
import { expect, it, vi } from 'vitest'
import { flushPromises, type VueWrapper } from '@vue/test-utils'
import { markRaw } from 'vue'
import fc from 'fast-check'
import { SignedOutError, UserChangedError } from '../../api/http-error'
import { RECOVERY_PURGE_CHANNEL } from '../../editor/visual/recovery-purge'
import type { VisualPostDocument } from '../../composables/useVisualPostDocument'
import { auth, hoisted, mountEditor, people, waitForAutomaticSave, wrappers } from './ManagedPostEditor.test-support'
import { memoryStorage, postFixture } from '../../composables/visual-post/test-fixtures'
// Loaded here, where the mocks below apply, before the helpers mount it.
import './ManagedPostEditor.vue'

vi.mock('../../router', () => ({ router: { push: vi.fn(async () => {}) } }))
vi.mock('../../composables/useAuth', async () => (await import('./ManagedPostEditor.test-support')).mocks.auth)
vi.mock('../../composables/useVisualPostDocument', async importOriginal => (await import('./ManagedPostEditor.test-support')).mocks.visualDocument(await importOriginal()))
vi.mock('../../api/post-documents', async importOriginal => ({ ...await importOriginal<typeof import('../../api/post-documents')>(), ...(await import('./ManagedPostEditor.test-support')).api }))
vi.mock('../../api/client', async importOriginal => (await import('./ManagedPostEditor.test-support')).mocks.client(await importOriginal()))
vi.mock('../../composables/visual-post/preview', async () => (await import('./ManagedPostEditor.test-support')).mocks.preview)

type Session = 'author' | 'other' | 'nobody'
type Step = { kind: 'type'; text: string } | { kind: 'signOutElsewhere' } | { kind: 'signInElsewhere'; who: 'author' | 'other' } | { kind: 'focus' } | { kind: 'reload' }
const words = fc.array(fc.constantFrom('cod', 'herring', 'boats', 'quay', 'six', 'ice', 'hall'), { minLength: 1, maxLength: 6 }).map(list => list.join(' '))
const step: fc.Arbitrary<Step> = fc.oneof(
  { weight: 4, arbitrary: words.map(text => ({ kind: 'type' as const, text })) },
  fc.constant({ kind: 'signOutElsewhere' as const }),
  fc.constantFrom('author' as const, 'other' as const).map(who => ({ kind: 'signInElsewhere' as const, who })),
  { weight: 2, arbitrary: fc.constant({ kind: 'focus' as const }) },
  fc.constant({ kind: 'reload' as const }),
)

/** A server holding one post, and the session cookie this browser sends with it. */
function server() {
  const state = { session: 'author' as Session, body: 'The boats came in before six.', revision: 1,
    /** Set once the page was refused or found another user signed in, until it finds the author signed in again. */
    pageKnowsSignedOut: false, sentWhileKnown: 0 }
  hoisted.transport = async flight => {
    if (state.pageKnowsSignedOut) state.sentWhileKnown++
    if (state.session !== 'author') { state.pageKnowsSignedOut = true; throw state.session === 'other' ? new UserChangedError() : new SignedOutError() }
    state.body = flight.requested.document.body
    return { ...postFixture(flight.requested.document, String(++state.revision)), location: { space: 'blog', category: 'journal', slug: 'a-story' } }
  }
  auth.currentUser = vi.fn(async () => {
    if (state.session === 'nobody') return null
    state.pageKnowsSignedOut = state.session === 'other'
    return people[state.session === 'author' ? 7 : 8]!
  })
  const saved = () => markRaw(postFixture({ ...postFixture().document, body: state.body }, String(state.revision)))
  return { state, saved }
}

function edit(owner: VisualPostDocument, body: string) {
  const { revision, document } = owner.session.snapshot()
  if (document.body === body) return
  const applied = owner.session.transact({ baseRevision: revision, origin: 'source', historyGroup: `typing-${revision}`, selection: { anchor: 0, head: 0, affinity: 'after' },
    edits: [{ range: { from: 0, to: new TextEncoder().encode(document.body).length }, expected: document.body, insert: body }] })
  expect(applied).not.toMatchObject({ kind: 'rejected' })
}
async function settle() { await vi.advanceTimersByTimeAsync(3_000); await flushPromises() }
const unsaved = (owner: VisualPostDocument) => owner.dirty.value || !!owner.pendingSave.value

it('never sends once it knows it is signed out, keeps a copy of unsaved text, and saves it once the author is back', async () => {
  await fc.assert(fc.asyncProperty(fc.array(step, { maxLength: 14 }), async steps => {
    const { state, saved } = server()
    const storage = memoryStorage()
    hoisted.storage = () => storage
    vi.stubGlobal('open', vi.fn())
    let { wrapper, owner } = await mountEditor(saved())
    vi.useFakeTimers()
    try {
      for (const next of steps) {
        if (next.kind === 'type') { edit(owner, next.text); await waitForAutomaticSave() }
        else if (next.kind === 'signOutElsewhere') {
          // Signing out in another tab ends the session and removes every browser copy.
          state.session = 'nobody'; storage.clear()
          const channel = new BroadcastChannel(RECOVERY_PURGE_CHANNEL); channel.postMessage('purged'); channel.close()
          vi.useRealTimers(); await vi.waitFor(() => { if (unsaved(owner)) expect(storage.records()).not.toEqual([]) }); vi.useFakeTimers()
        } else if (next.kind === 'signInElsewhere') state.session = next.who
        else if (next.kind === 'focus') { window.dispatchEvent(new Event('focus')); await settle() }
        else if (state.session === 'author') {
          // Signed out, the post page itself does not load, so only a reload with the author signed in reaches it.
          const before = owner.snapshot.value.document.body
          await settle(); vi.useRealTimers()
          wrapper.unmount(); wrappers.splice(wrappers.indexOf(wrapper), 1); await flushPromises()
          state.pageKnowsSignedOut = false
          ;({ wrapper, owner } = await mountEditor(saved()))
          vi.useFakeTimers()
          expect(owner.snapshot.value.document.body).toBe(before)
        }
        await settle()
        expect(state.sentWhileKnown).toBe(0)
        if (unsaved(owner)) expect(storage.records().map(record => record.snapshot.document.body)).toContain(owner.snapshot.value.document.body)
      }
      // The author signs in again and comes back to the tab, then types once more.
      state.session = 'author'
      window.dispatchEvent(new Event('focus')); await settle()
      edit(owner, `${owner.snapshot.value.document.body} done`); await waitForAutomaticSave(); await settle()
      expect(state.sentWhileKnown).toBe(0)
      expect(unsaved(owner)).toBe(false)
      expect(state.body).toBe(owner.snapshot.value.document.body)
      expect((wrapper as VueWrapper).find('.signed-out-state').exists()).toBe(false)
    } finally {
      vi.useRealTimers()
      wrappers.splice(0).forEach(mounted => mounted.unmount())
      await flushPromises()
    }
  }), { numRuns: 60 })
}, 120_000)
