/** ManagedPostEditor: saving, publishing, automatic saves and signing in again. */
import { expect, it, vi } from 'vitest'
import { flushPromises } from '@vue/test-utils'
import { markRaw } from 'vue'
import type { SaveFlight, PostDocumentState } from '../../editor/visual/save-flight'
import { memoryStorage, postFixture } from '../../composables/visual-post/test-fixtures'
import { movePostDocument } from '../../api/post-documents'
import { HttpError } from '../../api/http-error'
import { answers, api, auth, clickSave, hoisted, mountEditor, mountWithFakeTimers, named, notice, signInAs, signedOut, signedOutAfterRetry, waitForAutomaticSave, wrappers } from './ManagedPostEditor.test-support'
// Loaded here, where the mocks below apply, before the helpers mount it.
import './ManagedPostEditor.vue'
vi.mock('../../composables/useAuth', async () => (await import('./ManagedPostEditor.test-support')).mocks.auth)
vi.mock('../../composables/useVisualPostDocument', async importOriginal => (await import('./ManagedPostEditor.test-support')).mocks.visualDocument(await importOriginal()))
vi.mock('../../api/post-documents', async importOriginal => ({ ...await importOriginal<typeof import('../../api/post-documents')>(), ...(await import('./ManagedPostEditor.test-support')).api }))
vi.mock('../../composables/visual-post/preview', async () => (await import('./ManagedPostEditor.test-support')).mocks.preview)
vi.mock('../../composables/visual-post/refresh', async () => (await import('./ManagedPostEditor.test-support')).mocks.refresh)
vi.mock('../../api/client', async importOriginal => (await import('./ManagedPostEditor.test-support')).mocks.client(await importOriginal()))

it("changing a file post's address first saves it at its file address, then moves it", async () => {
  const flights: SaveFlight[] = []
  const file = markRaw({ location: { space: 'blog', category: 'journal', slug: 'story' }, document: postFixture().document, sourceHash: 'captured' })
  const saved = { ...postFixture(file.document), location: file.location, draftRevision: '1' }
  hoisted.transport = async flight => { flights.push(flight); expect(movePostDocument).not.toHaveBeenCalled(); return saved }
  const { wrapper, owner } = await mountEditor(undefined, file)
  expect(owner.dirty.value).toBe(false)
  await wrapper.find('button[aria-label="Article settings"]').trigger('click')
  wrapper.findComponent({ name: 'ManagedArticleSettings' }).vm.$emit('apply', { location: { category: 'notes', slug: 'story' }, metadata: {} })
  await flushPromises()
  expect(flights).toHaveLength(1)
  expect(flights[0]!.creation).toEqual({ category: 'journal', slug: 'story', file: { sourceHash: 'captured' } })
  expect(movePostDocument).toHaveBeenCalledExactlyOnceWith(saved.postId, saved.draftRevision, 'notes', 'story')
  expect(owner.saved.value?.location).toEqual({ space: 'blog', category: 'notes', slug: 'story' })
})

it.each(['東京の夜市', 'Привет мир'])('saves a first draft titled %s without a client slug and keeps the server slug', async title => {
  const flights: SaveFlight[] = []
  hoisted.transport = async flight => { flights.push(flight); return { ...postFixture(flight.requested.document), location: { space: 'blog', category: 'journal', slug: 'server-slug' } } }
  const { wrapper, owner } = await mountEditor()
  owner.editMetadata({ title })
  await clickSave(wrapper)
  expect(notice(wrapper)).toBe('')
  expect(flights).toHaveLength(1)
  expect(flights[0]!.creation).toEqual({ category: 'journal' })
  expect(owner.saved.value?.location.slug).toBe('server-slug')
  await wrapper.find('button[aria-label="Article settings"]').trigger('click')
  expect(wrapper.findComponent({ name: 'ManagedArticleSettings' }).props('slug')).toBe('server-slug')
})

it('names the missing title or category before saving', async () => {
  const transport = vi.fn()
  hoisted.transport = transport
  const { wrapper, owner } = await mountEditor()
  await clickSave(wrapper)
  expect(notice(wrapper)).toBe('Enter an article title before saving.')
  owner.editMetadata({ title: 'Night market' })
  await wrapper.find('button[aria-label="Article settings"]').trigger('click')
  wrapper.findComponent({ name: 'ManagedArticleSettings' }).vm.$emit('apply', { location: { category: '', slug: '' }, metadata: {} })
  await flushPromises()
  await clickSave(wrapper)
  expect(notice(wrapper)).toBe('Choose a category before saving.')
  expect(transport).not.toHaveBeenCalled()
})

it('sends a slug only when the author typed one, so the address follows the title', async () => {
  const flights: SaveFlight[] = []
  hoisted.transport = async flight => { flights.push(flight); return { ...postFixture(flight.requested.document), location: { space: 'blog', category: 'journal', slug: flight.creation!.slug ?? 'night-market' } } }
  const { wrapper, owner } = await mountEditor()
  owner.editMetadata({ title: 'Night Market' })
  await clickSave(wrapper)
  expect(flights[0]!.creation).toEqual({ category: 'journal' })
  const typed = await mountEditor()
  typed.owner.editMetadata({ title: 'Night Market' })
  await typed.wrapper.find('button[aria-label="Article settings"]').trigger('click')
  typed.wrapper.findComponent({ name: 'ManagedArticleSettings' }).vm.$emit('apply', { location: { category: 'journal', slug: 'stalls' }, metadata: {} })
  await flushPromises()
  await clickSave(typed.wrapper)
  expect(flights[1]!.creation).toEqual({ category: 'journal', slug: 'stalls' })
})

it('publishes a first draft titled in Japanese and names a missing category', async () => {
  const flights: SaveFlight[] = []
  hoisted.transport = async flight => { flights.push(flight); return { ...postFixture(flight.requested.document), location: { space: 'blog', category: 'journal', slug: 'server-slug' } } }
  const { wrapper, owner } = await mountEditor()
  const publishNow = async () => {
    await wrapper.find('.document-actions button.primary').trigger('click')
    await wrapper.findAll('.modal-actions button.primary').find(button => button.text() === 'Publish')!.trigger('click')
    await flushPromises()
  }
  await publishNow()
  expect(notice(wrapper)).toBe('Enter an article title before publishing.')
  owner.editMetadata({ title: '東京の夜市' })
  await wrapper.find('button[aria-label="Article settings"]').trigger('click')
  wrapper.findComponent({ name: 'ManagedArticleSettings' }).vm.$emit('apply', { location: { category: '', slug: '' }, metadata: {} })
  await flushPromises()
  await publishNow()
  expect(notice(wrapper)).toBe('Choose a category before publishing.')
  await wrapper.find('button[aria-label="Article settings"]').trigger('click')
  wrapper.findComponent({ name: 'ManagedArticleSettings' }).vm.$emit('apply', { location: { category: 'journal', slug: '' }, metadata: {} })
  await flushPromises()
  await publishNow()
  expect(flights.map(flight => flight.creation)).toEqual([{ category: 'journal' }])
  expect(notice(wrapper)).toBe('Article published')
})

it.each([[false, 'Delete this article?'], [true, 'Delete this article? Unsaved changes will be lost.']])('asks before deleting with unsaved changes %s', async (dirty, message) => {
  hoisted.transport = vi.fn()
  const confirm = vi.fn(() => false); vi.stubGlobal('confirm', confirm)
  // Test utils make mount props deeply reactive; the editor clones the initial state.
  const { wrapper, owner } = await mountEditor(markRaw(postFixture()))
  if (dirty) owner.editMetadata({ summary: 'Not saved yet' })
  expect(owner.dirty.value).toBe(dirty)
  await wrapper.find('button[aria-label="Article settings"]').trigger('click')
  wrapper.findComponent({ name: 'ManagedArticleSettings' }).vm.$emit('delete')
  await flushPromises()
  expect(confirm).toHaveBeenCalledExactlyOnceWith(message)
})

it('gives the source editor the saved post file for the language server', async () => {
  hoisted.transport = vi.fn()
  const { wrapper } = await mountEditor(markRaw(postFixture()))
  expect(wrapper.findComponent({ name: 'WritingEditor' }).vm.$attrs.lsp).toEqual({ enabled: false, projectRootUri: '', space: 'blog', documentPath: 'content/blog/journal/a-story.typ' })
})


it('shows Not saved with the server reason when an automatic save is refused', async () => {
  const flights: SaveFlight[] = []
  hoisted.transport = async flight => { flights.push(flight); throw new HttpError('Enter a title with letters or numbers.', 400, 'invalid') }
  const { wrapper, owner } = await mountWithFakeTimers()
  owner.editMetadata({ title: '!!!' })
  const document = owner.snapshot.value.document
  await waitForAutomaticSave()
  expect(flights.map(flight => flight.mode?.kind)).toEqual(['automatic'])
  expect(notice(wrapper)).toBe('Enter a title with letters or numbers.')
  expect(owner.snapshot.value.document).toEqual(document)
  expect(owner.snapshot.value.document.metadata.title).toBe('!!!')
  expect(wrapper.find('.save-status').text()).toBe('Not saved')
})

it('Save draft and automatic saves name one edit session', async () => {
  const flights: SaveFlight[] = []
  hoisted.transport = async flight => { flights.push(flight); return { ...postFixture(flight.requested.document), location: { space: 'blog', category: 'journal', slug: 'night-market' } } }
  const { wrapper, owner } = await mountWithFakeTimers()
  owner.editMetadata({ title: 'Night market' })
  await clickSave(wrapper)
  owner.editMetadata({ summary: 'Stalls by the river' })
  await waitForAutomaticSave()
  expect(flights.map(flight => flight.mode?.kind)).toEqual(['explicit', 'automatic'])
  expect(flights[0]!.mode!.editSession).toMatch(/^[0-9a-f-]{36}$/)
  expect(flights[1]!.mode!.editSession).toBe(flights[0]!.mode!.editSession)
})

it('sends no automatic save after Save draft saved the change', async () => {
  const flights: SaveFlight[] = []
  hoisted.transport = async flight => { flights.push(flight); return { ...postFixture(flight.requested.document), location: { space: 'blog', category: 'journal', slug: 'night-market' } } }
  const { wrapper, owner } = await mountWithFakeTimers()
  owner.editMetadata({ title: 'Night market' })
  await clickSave(wrapper)
  await vi.advanceTimersByTimeAsync(60_000)
  await flushPromises()
  expect(flights.map(flight => flight.mode?.kind)).toEqual(['explicit'])
})

it('an automatic first save moves the page to the post address', async () => {
  const created = { ...postFixture(), location: { space: 'blog', category: 'journal', slug: 'night-market' } }
  hoisted.transport = async flight => ({ ...created, document: flight.requested.document })
  const { wrapper, owner } = await mountWithFakeTimers()
  owner.editMetadata({ title: 'Night market' })
  await waitForAutomaticSave()
  const saved = wrapper.emitted('saved') as [PostDocumentState][] | undefined
  expect(saved).toHaveLength(1)
  expect(saved![0]![0].postId).toBe(created.postId)
  expect(saved![0]![0].location).toEqual(created.location)
})

it('an unanswered automatic save is retried with the same request id', async () => {
  const flights: SaveFlight[] = []
  hoisted.transport = async flight => {
    flights.push(flight)
    if (flights.length === 1) throw new TypeError('Failed to fetch')
    return { ...postFixture(flight.requested.document), location: { space: 'blog', category: 'journal', slug: 'night-market' } }
  }
  const { owner } = await mountWithFakeTimers()
  owner.editMetadata({ title: 'Night market' })
  await waitForAutomaticSave()
  expect(flights).toHaveLength(1)
  expect(owner.pendingSave.value).toBeTruthy()
  await vi.advanceTimersByTimeAsync(10_000)
  await flushPromises()
  expect(flights).toHaveLength(2)
  expect(flights[1]!.requestId).toBe(flights[0]!.requestId)
  expect(flights[1]!.mode).toEqual(flights[0]!.mode)
  expect(owner.pendingSave.value).toBeFalsy()
  expect(owner.saved.value?.postId).toBe(postFixture().postId)
})


it('opens the sign-in page in a new tab', async () => {
  // The app is served under its Vite base, as is its sign-in page.
  vi.stubEnv('BASE_URL', '/_kanri/')
  const { wrapper } = await signedOutAfterRetry()
  await named(wrapper, 'Sign in')!.trigger('click')
  expect(window.open).toHaveBeenCalledExactlyOnceWith(`${import.meta.env.BASE_URL}login`, '_blank', 'noopener')
  expect(window.open).toHaveBeenCalledWith('/_kanri/login', '_blank', 'noopener')
})

it('sends nothing on Save draft or Ctrl+S while signed out', async () => {
  const { wrapper, flights } = await signedOutAfterRetry()
  await wrapper.find('main').trigger('keydown', { key: 's', ctrlKey: true })
  await flushPromises()
  expect(flights).toHaveLength(2)
  expect(wrapper.get('.signed-out-state').text()).toBe('Signed out')
})

it('retries the pending save when the same user signs in again', async () => {
  // Storage that cannot record the refusal keeps the request pending.
  hoisted.storage = () => { const storage = memoryStorage(); return { ...storage, async write(key, value, update) { if (update?.kind === 'reject') throw new Error('Quota exceeded'); return storage.write(key, value, update) } } }
  const flights = answers('signed_out')
  const { wrapper, owner } = await signedOut(flights, async () => {})
  expect(owner.pendingSave.value).toBeTruthy()
  signInAs('7')
  await flushPromises()
  expect(flights).toHaveLength(2)
  expect(flights[1]!.requestId).toBe(flights[0]!.requestId)
  expect(owner.pendingSave.value).toBeFalsy()
  expect(wrapper.find('.save-status').text()).toBe('Saved')
  expect(auth.loadUser).not.toHaveBeenCalled()
})

it('saves the text at once when the same user signs in after the automatic retry found the session ended', async () => {
  const { wrapper, owner, flights } = await signedOutAfterRetry()
  expect(owner.pendingSave.value).toBeTruthy()
  signInAs('7')
  await flushPromises()
  expect(owner.failure.value).toBeNull()
  expect(flights).toHaveLength(3)
  // The first attempt may have reached the server, which knows the request by its id.
  expect(flights[2]!.requestId).toBe(flights[0]!.requestId)
  expect(flights[2]!.requested.document.metadata.title).toBe('Night market')
  expect(owner.saved.value?.document.metadata.title).toBe('Night market')
  expect(wrapper.find('.save-status').text()).toBe('Saved')
})

it('saves the text when the same user signs in after a manual Retry found the session ended', async () => {
  const flights = answers('lost', 'signed_out')
  const { wrapper, owner } = await signedOut(flights, async wrapper => { await named(wrapper, 'Retry')!.trigger('click'); await flushPromises() })
  expect(owner.pendingSave.value).toBeTruthy()
  expect(owner.dirty.value).toBe(true)
  signInAs('7')
  await flushPromises()
  // The automatic save, its retry, the retry again, and the save that the author asked for with Retry.
  expect(flights.map(flight => flight.mode?.kind)).toEqual(['automatic', 'automatic', 'automatic', 'explicit'])
  expect(flights[2]!.requestId).toBe(flights[0]!.requestId)
  expect(flights[2]!.requested.document.metadata.title).toBe('Night market')
  expect(wrapper.find('.save-status').text()).toBe('Saved')
})

it.each([['a different user', '8', 'Another user signed in'], ['nobody', null, 'Signed out']])('stays signed out when %s signs in', async (_, id, state) => {
  const { wrapper, owner, flights } = await signedOutAfterRetry()
  signInAs(id)
  await flushPromises()
  expect(auth.currentUser).toHaveBeenCalledTimes(1)
  expect(auth.loadUser).not.toHaveBeenCalled()
  await vi.advanceTimersByTimeAsync(120_000)
  await flushPromises()
  expect(flights).toHaveLength(2)
  expect(owner.failure.value?.code).toBe('signed_out')
  expect(wrapper.get('.signed-out-state').text()).toBe(state)
  expect(named(wrapper, 'Save draft')!.attributes('disabled')).toBeDefined()
  expect(named(wrapper, 'Sign in')).toBeDefined()
})

it('stops listening for sign-in after the page closes', async () => {
  const { wrapper } = await signedOutAfterRetry()
  wrapper.unmount(); wrappers.splice(wrappers.indexOf(wrapper), 1)
  signInAs('7')
  await flushPromises()
  expect(auth.currentUser).not.toHaveBeenCalled()
})

it('loads no versions while signed out, nor after someone else signs in, and loads them once the same author is back', async () => {
  const flights = answers('signed_out')
  api.getPostVersions.mockResolvedValue({ publishedTotal: 0, published: [], drafts: [] })
  vi.stubGlobal('open', vi.fn())
  const { wrapper, owner } = await mountEditor(markRaw(postFixture()))
  vi.useFakeTimers()
  owner.editMetadata({ title: 'Night market' })
  await waitForAutomaticSave()
  expect(flights).toHaveLength(1)
  expect(wrapper.get('.signed-out-state').text()).toBe('Signed out')
  const versions = () => wrapper.findAll('.editor-status button').find(button => button.text() === 'Versions')!
  /** Opens Versions, then Article settings, which loads the version counts. */
  async function openEverything() {
    await versions().trigger('click')
    const shown = wrapper.findComponent({ name: 'ManagedVersionsDialog' }).exists()
    await wrapper.find('button[aria-label="Article settings"]').trigger('click')
    await flushPromises()
    return shown
  }
  expect(await openEverything()).toBe(false)
  expect(api.getPostVersions).not.toHaveBeenCalled()
  signInAs('8')
  await flushPromises()
  expect(await openEverything()).toBe(false)
  expect(api.getPostVersions).not.toHaveBeenCalled()
  signInAs('7')
  await flushPromises()
  expect(wrapper.find('.save-status').text()).toBe('Saved')
  expect(await openEverything()).toBe(true)
  expect(api.getPostVersions).toHaveBeenCalled()
})
