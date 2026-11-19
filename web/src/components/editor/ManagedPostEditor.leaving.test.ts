/** ManagedPostEditor: leaving the page, closing the tab and signing out. */
import { expect, it, vi } from 'vitest'
import { flushPromises, type VueWrapper } from '@vue/test-utils'
import { markRaw } from 'vue'
import type { SaveFlight, PostDocumentState } from '../../editor/visual/save-flight'
import type { VisualPostDocument } from '../../composables/useVisualPostDocument'
import { deferred, memoryStorage, postFixture } from '../../composables/visual-post/test-fixtures'
import { SignedOutError } from '../../api/http-error'
import { answers, clickSave, draftKey, hoisted, located, mountEditor, mountWithFakeTimers, named, postKey, storedCopy, waitForAutomaticSave, wrappers } from './ManagedPostEditor.test-support'
// Loaded here, where the mocks below apply, before the helpers mount it.
import './ManagedPostEditor.vue'
vi.mock('../../composables/useAuth', async () => (await import('./ManagedPostEditor.test-support')).mocks.auth)
vi.mock('../../composables/useVisualPostDocument', async importOriginal => (await import('./ManagedPostEditor.test-support')).mocks.visualDocument(await importOriginal()))
vi.mock('../../api/post-documents', async importOriginal => ({ ...await importOriginal<typeof import('../../api/post-documents')>(), ...(await import('./ManagedPostEditor.test-support')).api }))
vi.mock('../../composables/visual-post/preview', async () => (await import('./ManagedPostEditor.test-support')).mocks.preview)
vi.mock('../../composables/visual-post/refresh', async () => (await import('./ManagedPostEditor.test-support')).mocks.refresh)
vi.mock('../../api/client', async importOriginal => (await import('./ManagedPostEditor.test-support')).mocks.client(await importOriginal()))

const canLeave = (wrapper: VueWrapper) => (wrapper.vm as unknown as { canLeave(): Promise<boolean> }).canLeave()
const leaveDialogs = (wrapper: VueWrapper) => wrapper.findAll('.stub-dialog').filter(found => found.find('h2').text() === 'Leave without saving?')
const leaveButton = (wrapper: VueWrapper, name: string) => leaveDialogs(wrapper)[0]!.findAll('.modal-actions button').find(button => button.text() === name)!
/** A new post with text in its summary and no title, its browser copy written. */
async function untitledPost() {
  hoisted.transport = vi.fn()
  const storage = memoryStorage(); hoisted.storage = () => storage
  vi.stubGlobal('confirm', vi.fn(() => true))
  const mounted = await mountEditor()
  mounted.owner.editMetadata({ summary: 'Stalls by the river' }); await mounted.owner.flushRecovery()
  expect(await storage.read(draftKey)).toBeDefined()
  return { ...mounted, storage }
}

it('asks before leaving a new post with text and no title', async () => {
  const { wrapper } = await untitledPost()
  const answer = canLeave(wrapper)
  await flushPromises()
  const second = canLeave(wrapper)
  await flushPromises()
  const dialogs = leaveDialogs(wrapper)
  expect(dialogs).toHaveLength(1)
  expect(dialogs[0]!.find('p').text()).toBe('This post has no title, so it has not been saved.')
  expect(dialogs[0]!.find('.close-button').attributes('aria-label')).toBe('Close leave without saving')
  expect(dialogs[0]!.findAll('.modal-actions button').map(button => [button.text(), button.classes('primary')])).toEqual([['Leave', false], ['Stay', true]])
  expect(window.confirm).not.toHaveBeenCalled()
  await leaveButton(wrapper, 'Stay').trigger('click')
  expect(await answer).toBe(false)
  expect(await second).toBe(false)
})

it('Leave removes the browser copy and allows leaving', async () => {
  const { wrapper, storage } = await untitledPost()
  const answer = canLeave(wrapper)
  await flushPromises()
  await leaveButton(wrapper, 'Leave').trigger('click')
  expect(await answer).toBe(true)
  expect(await storage.read(draftKey)).toBeUndefined()
  // Closing the page afterwards writes no new copy.
  wrapper.unmount(); wrappers.splice(wrappers.indexOf(wrapper), 1)
  await flushPromises()
  expect(await storage.read(draftKey)).toBeUndefined()
})

it('Stay keeps the editor open', async () => {
  const { wrapper, storage } = await untitledPost()
  const answer = canLeave(wrapper)
  await flushPromises()
  await leaveButton(wrapper, 'Stay').trigger('click')
  expect(await answer).toBe(false)
  await flushPromises()
  expect(leaveDialogs(wrapper)).toHaveLength(0)
  expect(await storage.read(draftKey)).toBeDefined()
})

it('the close button of the leave dialog answers Stay', async () => {
  const { wrapper, storage } = await untitledPost()
  const answer = canLeave(wrapper)
  await flushPromises()
  await leaveDialogs(wrapper)[0]!.find('.close-button').trigger('click')
  expect(await answer).toBe(false)
  await flushPromises()
  expect(leaveDialogs(wrapper)).toHaveLength(0)
  expect(await storage.read(draftKey)).toBeDefined()
})

it('leaves a new post with no text and no title without asking', async () => {
  hoisted.transport = vi.fn()
  vi.stubGlobal('confirm', vi.fn(() => false))
  const { wrapper } = await mountEditor()
  expect(await canLeave(wrapper)).toBe(true)
  expect(leaveDialogs(wrapper)).toHaveLength(0)
  expect(window.confirm).not.toHaveBeenCalled()
})

it('a file post whose title was cleared does not open the leave dialog', async () => {
  hoisted.transport = vi.fn()
  vi.stubGlobal('confirm', vi.fn(() => false))
  const file = markRaw({ location: { space: 'blog', category: 'journal', slug: 'story' }, document: postFixture().document, sourceHash: 'captured' })
  const { wrapper, owner } = await mountEditor(undefined, file)
  owner.editMetadata({ title: '' }); await owner.flushRecovery()
  expect(await canLeave(wrapper)).toBe(true)
  expect(leaveDialogs(wrapper)).toHaveLength(0)
})

it('leaving saves a waiting change first', async () => {
  const flights = answers('saved')
  vi.stubGlobal('confirm', vi.fn(() => false))
  const { wrapper, owner } = await mountWithFakeTimers()
  owner.editMetadata({ title: 'Night market' })
  await vi.advanceTimersByTimeAsync(1_000)
  expect(flights).toHaveLength(0)
  expect(await canLeave(wrapper)).toBe(true)
  expect(flights.map(flight => flight.mode?.kind)).toEqual(['automatic'])
  expect(owner.saved.value?.document.metadata.title).toBe('Night market')
  expect(window.confirm).not.toHaveBeenCalled()
})

function unloadPrevented() {
  const event = new Event('beforeunload', { cancelable: true })
  window.dispatchEvent(event)
  return event.defaultPrevented
}

it('closing the tab is held while a new post has unsaved changes, even with a current browser copy', async () => {
  const { owner } = await untitledPost()
  expect(owner.recoveryCurrent.value).toBe(true)
  expect(unloadPrevented()).toBe(true)
})

it('closing the tab is held while a save is pending', async () => {
  hoisted.transport = () => new Promise(() => {})
  storedCopy('post', true)
  const { wrapper, owner } = await mountEditor(markRaw(postFixture()))
  await named(wrapper, 'Retry')!.trigger('click')
  await flushPromises()
  // Saving, so the header does not show a failure; the copy is current.
  expect(owner.busy.value).toBe(true)
  expect(owner.pendingSave.value).toBeTruthy()
  expect(owner.recoveryCurrent.value).toBe(true)
  expect(unloadPrevented()).toBe(true)
})

it('closing the tab is held while the header shows a failed save', async () => {
  hoisted.transport = vi.fn()
  const { wrapper, owner } = await mountEditor(markRaw(postFixture()))
  // An unconfirmed answer whose pending request is no longer held, as when another tab holds it.
  owner.failure.value = { code: 'unconfirmed' }
  await flushPromises()
  expect(owner.dirty.value).toBe(false)
  expect(owner.pendingSave.value).toBeFalsy()
  expect(wrapper.find('.save-status').text()).toBe('Not saved: the server did not respond.')
  expect(unloadPrevented()).toBe(true)
})

it('closing the tab is held while a saved post has changes not yet copied to this browser', async () => {
  hoisted.transport = vi.fn()
  const { owner } = await mountEditor(markRaw(postFixture()))
  owner.editMetadata({ summary: 'Typed here' })
  expect(owner.recoveryCurrent.value).toBe(false)
  expect(unloadPrevented()).toBe(true)
})

it('closing the tab is not held when a saved post has its changes copied to this browser', async () => {
  hoisted.transport = vi.fn()
  const { owner } = await mountEditor(markRaw(postFixture()))
  owner.editMetadata({ summary: 'Typed here' }); await owner.flushRecovery()
  expect(owner.recoveryCurrent.value).toBe(true)
  expect(unloadPrevented()).toBe(false)
})

it('a new post whose first save got no answer does not say it was never saved', async () => {
  answers('lost')
  vi.stubGlobal('confirm', vi.fn(() => false))
  const { wrapper, owner } = await mountEditor()
  owner.editMetadata({ title: 'Night market', summary: 'Stalls by the river' })
  await clickSave(wrapper)
  expect(owner.pendingSave.value).toBeTruthy()
  owner.editMetadata({ title: '' }); await owner.flushRecovery()
  const answer = canLeave(wrapper)
  await flushPromises()
  expect(leaveDialogs(wrapper)).toHaveLength(0)
  expect(await answer).toBe(true)
})

it('closing the editor answers an open leave question', async () => {
  const { wrapper } = await untitledPost()
  const answer = canLeave(wrapper)
  await flushPromises()
  expect(leaveDialogs(wrapper)).toHaveLength(1)
  wrapper.unmount(); wrappers.splice(wrappers.indexOf(wrapper), 1)
  await expect(Promise.race([answer, new Promise(resolve => setTimeout(() => resolve('unanswered'), 50))])).resolves.toBe(true)
})

const canSignOut = (wrapper: VueWrapper) => (wrapper.vm as unknown as { canSignOut(): Promise<boolean> }).canSignOut()
const signOutDialogs = (wrapper: VueWrapper) => wrapper.findAll('.stub-dialog').filter(found => found.find('h2').text() === 'Sign out without saving?')
const signOutButton = (wrapper: VueWrapper, name: string) => signOutDialogs(wrapper)[0]!.findAll('.modal-actions button').find(button => button.text() === name)!
/** What the page does once every logout check has agreed. */
const stopForSignOut = (wrapper: VueWrapper) => (wrapper.vm as unknown as { stopForSignOut(): void }).stopForSignOut()

it('signing out stops browser copy writes before the editor closes', async () => {
  hoisted.transport = vi.fn()
  const storage = memoryStorage(), write = vi.spyOn(storage, 'write'); hoisted.storage = () => storage
  const { wrapper, owner } = await mountEditor(markRaw(postFixture()))
  vi.useFakeTimers()
  expect(await canSignOut(wrapper)).toBe(true)
  stopForSignOut(wrapper)
  owner.editMetadata({ summary: 'Typed while signing out' })
  await vi.advanceTimersByTimeAsync(60_000)
  wrapper.unmount(); wrappers.splice(wrappers.indexOf(wrapper), 1)
  await flushPromises()
  expect(write).not.toHaveBeenCalled()
  expect(hoisted.transport).not.toHaveBeenCalled()
  expect(await storage.read(postKey)).toBeUndefined()
})

it('saves unsaved changes before signing out when it can', async () => {
  const flights = answers('saved')
  vi.stubGlobal('confirm', vi.fn(() => false))
  const { wrapper, owner } = await mountWithFakeTimers()
  owner.editMetadata({ title: 'Night market' })
  expect(await canSignOut(wrapper)).toBe(true)
  expect(flights.map(flight => flight.mode?.kind)).toEqual(['automatic'])
  expect(owner.saved.value?.document.metadata.title).toBe('Night market')
  expect(signOutDialogs(wrapper)).toHaveLength(0)
  expect(window.confirm).not.toHaveBeenCalled()
})

it('retries a pending save before signing out', async () => {
  const flights = answers('lost', 'saved')
  const { wrapper, owner } = await mountWithFakeTimers()
  owner.editMetadata({ title: 'Night market' })
  await clickSave(wrapper)
  expect(owner.pendingSave.value).toBeTruthy()
  expect(await canSignOut(wrapper)).toBe(true)
  expect(flights).toHaveLength(2)
  expect(flights[1]!.requestId).toBe(flights[0]!.requestId)
  expect(owner.pendingSave.value).toBeFalsy()
  expect(signOutDialogs(wrapper)).toHaveLength(0)
})

it('asks before signing out when the changes cannot be saved', async () => {
  const { wrapper, storage } = await untitledPost()
  const answer = canSignOut(wrapper)
  await flushPromises()
  const again = canSignOut(wrapper), leaving = canLeave(wrapper)
  await flushPromises()
  const dialogs = signOutDialogs(wrapper)
  expect(dialogs).toHaveLength(1)
  expect(leaveDialogs(wrapper)).toHaveLength(0)
  expect(dialogs[0]!.find('p').text()).toBe('This post has changes that are not saved.')
  expect(dialogs[0]!.find('.close-button').attributes('aria-label')).toBe('Close sign out without saving')
  expect(dialogs[0]!.findAll('.modal-actions button').map(button => [button.text(), button.classes('primary')])).toEqual([['Sign out', false], ['Stay', true]])
  await signOutButton(wrapper, 'Stay').trigger('click')
  expect(await answer).toBe(false)
  expect(await again).toBe(false)
  expect(await leaving).toBe(false)
  expect(await storage.read(draftKey)).toBeDefined()
  // The close button answers Stay too.
  const closed = canSignOut(wrapper)
  await flushPromises()
  await signOutDialogs(wrapper)[0]!.find('.close-button').trigger('click')
  expect(await closed).toBe(false)
  await flushPromises()
  expect(signOutDialogs(wrapper)).toHaveLength(0)
  expect(window.confirm).not.toHaveBeenCalled()
})

it('Sign out allows signing out and writes no copy afterwards', async () => {
  const { wrapper, owner, storage } = await untitledPost()
  const write = vi.spyOn(storage, 'write')
  const answer = canSignOut(wrapper)
  await flushPromises()
  await signOutButton(wrapper, 'Sign out').trigger('click')
  expect(await answer).toBe(true)
  stopForSignOut(wrapper)
  owner.editMetadata({ summary: 'Typed after signing out' })
  wrapper.unmount(); wrappers.splice(wrappers.indexOf(wrapper), 1)
  await flushPromises()
  expect(write).not.toHaveBeenCalled()
})

it('after signing out, a leave check answers at once', async () => {
  const { wrapper } = await untitledPost()
  const answer = canSignOut(wrapper)
  await flushPromises()
  await signOutButton(wrapper, 'Sign out').trigger('click')
  expect(await answer).toBe(true)
  stopForSignOut(wrapper)
  expect(await canLeave(wrapper)).toBe(true)
  await flushPromises()
  expect(leaveDialogs(wrapper)).toHaveLength(0)
  expect(signOutDialogs(wrapper)).toHaveLength(0)
  expect(window.confirm).not.toHaveBeenCalled()
})

it('closing the editor answers an open sign-out question and keeps the copy until the logout goes ahead', async () => {
  const { wrapper, owner, storage } = await untitledPost()
  const answer = canSignOut(wrapper)
  await flushPromises()
  expect(signOutDialogs(wrapper)).toHaveLength(1)
  owner.editMetadata({ summary: 'Typed before closing' })
  wrapper.unmount(); wrappers.splice(wrappers.indexOf(wrapper), 1)
  await expect(Promise.race([answer, new Promise(resolve => setTimeout(() => resolve('unanswered'), 50))])).resolves.toBe(true)
  await flushPromises()
  expect((await storage.read(draftKey) as { snapshot: { document: { metadata: { summary: string } } } } | undefined)?.snapshot.document.metadata.summary).toBe('Typed before closing')
})

it('a sign-out the editor allowed but the logout refused leaves it saving and writing copies', async () => {
  const flights = answers('saved')
  const storage = memoryStorage(), write = vi.spyOn(storage, 'write'); hoisted.storage = () => storage
  const { wrapper, owner } = await mountEditor(markRaw(postFixture()))
  vi.useFakeTimers()
  expect(await canSignOut(wrapper)).toBe(true)
  owner.editMetadata({ summary: 'Typed after a refused logout' })
  await vi.advanceTimersByTimeAsync(1_000)
  expect(write).toHaveBeenCalled()
  await waitForAutomaticSave()
  expect(flights.map(flight => flight.requested.document.metadata.summary)).toEqual(['Typed after a refused logout'])
})

it.each([['a confirmed save', 'saved'], ['a session that ended', 'signed_out'], ['no answer', 'lost']] as const)('a save in flight at sign-out writes nothing to browser storage after the stop: %s', async (_, reply) => {
  const response = deferred<PostDocumentState>(), flights: SaveFlight[] = []
  hoisted.transport = flight => { flights.push(flight); return response.promise }
  const storage = memoryStorage(), write = vi.spyOn(storage, 'write'); hoisted.storage = () => storage
  const logged = vi.spyOn(console, 'error')
  const { wrapper, owner } = await mountEditor(markRaw(postFixture()))
  vi.useFakeTimers()
  owner.editMetadata({ summary: 'Sent while signing out' })
  await waitForAutomaticSave()
  expect(flights).toHaveLength(1)
  expect(owner.busy.value).toBe(true)
  const answer = canSignOut(wrapper)
  await flushPromises()
  await signOutButton(wrapper, 'Sign out').trigger('click')
  expect(await answer).toBe(true)
  stopForSignOut(wrapper)
  // The purge runs here; nothing this page does may write after it.
  write.mockClear()
  if (reply === 'saved') response.resolve(located(flights[0]!))
  else response.reject(reply === 'signed_out' ? new SignedOutError() : new TypeError('Failed to fetch'))
  await flushPromises()
  await vi.advanceTimersByTimeAsync(60_000)
  wrapper.unmount(); wrappers.splice(wrappers.indexOf(wrapper), 1)
  await flushPromises()
  expect(write).not.toHaveBeenCalled()
  expect(flights).toHaveLength(1)
  expect(logged).not.toHaveBeenCalled()
  logged.mockRestore()
})

it('closing the editor during the sign-out question answers only once its last copy is written', async () => {
  hoisted.transport = vi.fn()
  vi.stubGlobal('confirm', vi.fn(() => true))
  const storage = memoryStorage()
  let held: Promise<void> | undefined
  hoisted.storage = () => ({ ...storage, async write(key, value, update) { await held; return storage.write(key, value, update) } })
  const { wrapper, owner } = await mountEditor()
  owner.editMetadata({ summary: 'Stalls by the river' }); await owner.flushRecovery()
  const answer = canSignOut(wrapper)
  await flushPromises()
  expect(signOutDialogs(wrapper)).toHaveLength(1)
  const release = deferred<void>(); held = release.promise
  owner.editMetadata({ summary: 'Typed before closing' })
  let answered: boolean | undefined
  void answer.then(value => { answered = value })
  wrapper.unmount(); wrappers.splice(wrappers.indexOf(wrapper), 1)
  await new Promise(resolve => setTimeout(resolve, 50)); await flushPromises()
  // Logout waits for this answer before it clears the store, so it must not come while the write is held.
  expect(answered).toBeUndefined()
  release.resolve()
  expect(await answer).toBe(true)
  expect((await storage.read(draftKey) as { snapshot: { document: { metadata: { summary: string } } } } | undefined)?.snapshot.document.metadata.summary).toBe('Typed before closing')
})

it('an editor still opening when sign-out goes ahead writes nothing once it opens or closes', async () => {
  hoisted.transport = vi.fn()
  const storage = storedCopy('post'), write = vi.spyOn(storage, 'write')
  const opening = deferred<void>()
  hoisted.storage = () => ({ ...storage, async read(key) { await opening.promise; return storage.read(key) } })
  const { wrapper } = await mountEditor(markRaw(postFixture()))
  const vm = wrapper.vm as unknown as { owner?: VisualPostDocument }
  expect(vm.owner).toBeUndefined()
  stopForSignOut(wrapper)
  write.mockClear()
  opening.resolve()
  await flushPromises()
  expect(vm.owner?.recovered.value).toBe(true)
  await vm.owner!.flushRecovery()
  wrapper.unmount(); wrappers.splice(wrappers.indexOf(wrapper), 1)
  await flushPromises()
  expect(write).not.toHaveBeenCalled()
})
