import { afterEach, expect, it, vi } from 'vitest'
import { flushPromises, shallowMount, type VueWrapper } from '@vue/test-utils'
import { defineComponent, h, markRaw, ref } from 'vue'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import type { SaveFlight, PostDocumentState } from '../../editor/visual/save-flight'
import type { VisualPostDocument } from '../../composables/useVisualPostDocument'
import type { RecoveryStorage } from '../../editor/visual/recovery'
import { deferred, documentFixture, ids, memoryStorage, postFixture } from '../../composables/visual-post/test-fixtures'
import ManagedPostEditor from './ManagedPostEditor.vue'
import { discardPostDraft, getLiveComparison, getPostDocument, movePostDocument } from '../../api/post-documents'
import { HttpError, SignedOutError } from '../../api/http-error'

const hoisted = vi.hoisted(() => ({ transport: undefined as unknown as (flight: SaveFlight) => Promise<PostDocumentState>, storage: undefined as undefined | (() => RecoveryStorage) }))
/** Whether the stub writing editor reports an open input-method composition. */
let composingNow = false
const auth = vi.hoisted(() => ({ loadUser: (() => {}) as () => Promise<void>, currentUserId: (() => {}) as () => Promise<string | null> }))
vi.mock('../../composables/useAuth', () => ({ useAuth: () => auth }))
vi.mock('../../composables/useVisualPostDocument', async importOriginal => {
  const original = await importOriginal<typeof import('../../composables/useVisualPostDocument')>()
  const { createRecoveryStore } = await import('../../editor/visual/recovery')
  return { ...original, useVisualPostDocument: (options: Parameters<typeof original.useVisualPostDocument>[0]) =>
    original.useVisualPostDocument({ ...options, recovery: createRecoveryStore((hoisted.storage ?? memoryStorage)()), transport: flight => hoisted.transport(flight) }) }
})
vi.mock('../../api/post-documents', async importOriginal => ({
  ...await importOriginal<typeof import('../../api/post-documents')>(),
  getPostDocument: vi.fn(async () => postFixture(documentFixture('Saved on the server'), '2')),
  restorePostDocument: vi.fn(async () => postFixture(documentFixture('Restored version'), '3')),
  publishPostDocument: vi.fn(async () => ({ id: 'operation', status: 'succeeded', revision: 2, details: null })),
  discardPostDraft: vi.fn(), getLiveComparison: vi.fn(),
  deletePostDocument: vi.fn(async () => ({ id: 'operation', status: 'succeeded', revision: 2, details: null })),
  movePostDocument: vi.fn(async (postId: string, revision: string, category: string, slug: string) => {
    const saved = postFixture()
    if (postId !== saved.postId || revision !== saved.draftRevision) throw new Error('Document changed')
    return { ...saved, draftRevision: '2', location: { space: 'blog', category, slug } }
  }),
}))
vi.mock('../../composables/visual-post/preview', () => ({
  createDocumentPreview: () => ({ state: ref({ status: 'idle' }), html: ref(''), compile() {}, invalidate() {}, setEnabled() {}, dispose() {} }),
}))
vi.mock('../../composables/visual-post/refresh', () => ({
  createTableRefresh: () => ({ states: ref({}), refresh() {}, dispose() {} }),
}))

// The writing editor is replaced by a stub that renders the host's slots and exposes the calls the page makes on it.
const writing = defineComponent({ name: 'WritingEditor', inheritAttrs: false, setup(_, { expose, slots }) {
  expose({ settled: async () => {}, composing: () => composingNow, selection: () => ({ anchor: 0, head: 0, affinity: 'after' }), undo() {}, redo() {}, focus() {} })
  return () => h('div', [slots.notices?.(), slots.head?.()])
} })
const dialog = defineComponent({ name: 'ManagedEditorDialog', props: { title: String, closeLabel: String }, emits: ['close'], setup(props, { slots, emit }) {
  return () => h('div', { class: 'stub-dialog' }, [h('h2', props.title), h('button', { class: 'close-button', 'aria-label': props.closeLabel, onClick: () => emit('close') }), slots.default?.()])
} })
const stubs = { WritingEditor: writing, ManagedEditorDialog: dialog, ManagedEditorNotice: false, PostPageHeader: false }
const wrappers: VueWrapper[] = []
afterEach(() => { composingNow = false; hoisted.storage = undefined; vi.useRealTimers(); wrappers.splice(0).forEach(wrapper => wrapper.unmount()); vi.unstubAllGlobals(); vi.unstubAllEnvs(); vi.mocked(movePostDocument).mockClear(); vi.mocked(getPostDocument).mockClear(); vi.mocked(discardPostDraft).mockReset(); vi.mocked(getLiveComparison).mockReset() })
async function mountEditor(initial?: PostDocumentState, file?: { location: PostDocumentState['location']; document: PostDocumentState['document']; sourceHash: string }) {
  const wrapper = shallowMount(ManagedPostEditor, { props: { userId: '7', author: 'Ada', space: 'blog', spaceName: 'Blog', category: 'journal',
    categories: [{ slug: 'journal', name: 'Journal' }], draftSessionId: ids.draft, ...(initial ? { initial } : {}), ...(file ? { file } : {}) }, global: { stubs, plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })] } })
  wrappers.push(wrapper)
  await flushPromises()
  const owner = (wrapper.vm as unknown as { owner: VisualPostDocument }).owner
  return { wrapper, owner }
}
function notice(wrapper: VueWrapper) { return wrapper.find('.editor-notice').exists() ? wrapper.find('.editor-notice').text() : '' }

it("changing a file post's address first saves it at its file address, then moves it", async () => {
  const flights: SaveFlight[] = []
  const file = markRaw({ location: { space: 'blog', category: 'journal', slug: 'story' }, document: postFixture().document, sourceHash: 'captured' })
  const saved = { ...postFixture(file.document), location: file.location, draftRevision: '1' }
  hoisted.transport = async flight => { flights.push(flight); expect(movePostDocument).not.toHaveBeenCalled(); return saved }
  const { wrapper, owner } = await mountEditor(undefined, file)
  expect(owner.dirty.value).toBe(false)
  await wrapper.find('button[aria-label="Article settings"]').trigger('click')
  wrapper.findComponent({ name: 'ManagedArticleSettings' }).vm.$emit('apply', { category: 'notes', slug: 'story', metadata: {} })
  await flushPromises()
  expect(flights).toHaveLength(1)
  expect(flights[0]!.creation).toEqual({ category: 'journal', slug: 'story', file: { sourceHash: 'captured' } })
  expect(movePostDocument).toHaveBeenCalledExactlyOnceWith(saved.postId, saved.draftRevision, 'notes', 'story')
  expect(owner.saved.value?.location).toEqual({ space: 'blog', category: 'notes', slug: 'story' })
})
async function clickSave(wrapper: VueWrapper) {
  await wrapper.findAll('button').find(button => button.text() === 'Save draft')!.trigger('click')
  await flushPromises()
}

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
  wrapper.findComponent({ name: 'ManagedArticleSettings' }).vm.$emit('apply', { slug: '', category: '', metadata: {} })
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
  typed.wrapper.findComponent({ name: 'ManagedArticleSettings' }).vm.$emit('apply', { slug: 'stalls', category: 'journal', metadata: {} })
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
    await wrapper.findAll('.modal-actions button.primary').find(button => button.text() === 'Publish now')!.trigger('click')
    await flushPromises()
  }
  await publishNow()
  expect(notice(wrapper)).toBe('Enter an article title before publishing.')
  owner.editMetadata({ title: '東京の夜市' })
  await wrapper.find('button[aria-label="Article settings"]').trigger('click')
  wrapper.findComponent({ name: 'ManagedArticleSettings' }).vm.$emit('apply', { slug: '', category: '', metadata: {} })
  await flushPromises()
  await publishNow()
  expect(notice(wrapper)).toBe('Choose a category before publishing.')
  await wrapper.find('button[aria-label="Article settings"]').trigger('click')
  wrapper.findComponent({ name: 'ManagedArticleSettings' }).vm.$emit('apply', { slug: '', category: 'journal', metadata: {} })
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

/** Mounts with fake timers so a test can run the automatic save timer; `flushPromises` keeps its real scheduler. */
async function mountWithFakeTimers() {
  const mounted = await mountEditor()
  vi.useFakeTimers()
  return mounted
}
async function waitForAutomaticSave() {
  await vi.advanceTimersByTimeAsync(3_000)
  await flushPromises()
}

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

const named = (wrapper: VueWrapper, name: string) => wrapper.findAll('.document-actions button').find(button => button.text() === name)
const located = (flight: SaveFlight) => ({ ...postFixture(flight.requested.document), location: { space: 'blog', category: 'journal', slug: 'night-market' } })
/** Answers each save in turn: `lost` is no answer, `signed_out` a 401, anything else a confirmed save. */
function answers(...replies: ('lost' | 'signed_out' | 'saved')[]) {
  const flights: SaveFlight[] = []
  hoisted.transport = async flight => {
    const reply = replies[flights.push(flight) - 1] ?? 'saved'
    if (reply === 'lost') throw new TypeError('Failed to fetch')
    if (reply === 'signed_out') throw new SignedOutError()
    return located(flight)
  }
  return flights
}
/** Types a title, then lets the automatic save run with the given answers until the page shows it is signed out. */
async function signedOut(flights: SaveFlight[], until: (wrapper: VueWrapper) => Promise<void>) {
  vi.stubGlobal('open', vi.fn())
  const mounted = await mountWithFakeTimers()
  mounted.owner.editMetadata({ title: 'Night market' })
  await waitForAutomaticSave()
  await until(mounted.wrapper)
  expect(mounted.wrapper.find('.save-status').text()).toBe('You are signed out. Sign in again to save.')
  return { ...mounted, flights }
}
/** The first automatic save gets no response; its automatic retry finds the session ended. */
const signedOutAfterRetry = () => signedOut(answers('lost', 'signed_out'), async () => { await vi.advanceTimersByTimeAsync(10_000); await flushPromises() })
function signInAs(id: string | null) {
  auth.loadUser = vi.fn(async () => {})
  auth.currentUserId = vi.fn(async () => id)
  window.dispatchEvent(new Event('focus'))
}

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
  expect(wrapper.find('.save-status').text()).toBe('You are signed out. Sign in again to save.')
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
  expect(owner.pendingSave.value).toBeFalsy()
  signInAs('7')
  await flushPromises()
  expect(owner.failure.value).toBeNull()
  expect(flights).toHaveLength(3)
  expect(flights[2]!.requested.document.metadata.title).toBe('Night market')
  expect(owner.saved.value?.document.metadata.title).toBe('Night market')
  expect(wrapper.find('.save-status').text()).toBe('Saved')
})

it('saves the text when the same user signs in after a manual Retry found the session ended', async () => {
  const flights = answers('lost', 'signed_out')
  const { wrapper, owner } = await signedOut(flights, async wrapper => { await named(wrapper, 'Retry')!.trigger('click'); await flushPromises() })
  expect(owner.pendingSave.value).toBeFalsy()
  expect(owner.dirty.value).toBe(true)
  signInAs('7')
  await flushPromises()
  expect(flights).toHaveLength(3)
  expect(flights[2]!.requestId).not.toBe(flights[0]!.requestId)
  expect(flights[2]!.requested.document.metadata.title).toBe('Night market')
  expect(wrapper.find('.save-status').text()).toBe('Saved')
})

it.each([['a different user', '8'], ['nobody', null]])('stays signed out when %s signs in', async (_, id) => {
  const { wrapper, owner, flights } = await signedOutAfterRetry()
  signInAs(id)
  await flushPromises()
  expect(auth.currentUserId).toHaveBeenCalledTimes(1)
  expect(auth.loadUser).not.toHaveBeenCalled()
  await vi.advanceTimersByTimeAsync(120_000)
  await flushPromises()
  expect(flights).toHaveLength(2)
  expect(owner.failure.value?.code).toBe('signed_out')
  expect(wrapper.find('.save-status').text()).toBe('You are signed out. Sign in again to save.')
  expect(named(wrapper, 'Save draft')!.attributes('disabled')).toBeDefined()
  expect(named(wrapper, 'Sign in')).toBeDefined()
})

it('stops listening for sign-in after the page closes', async () => {
  const { wrapper } = await signedOutAfterRetry()
  wrapper.unmount(); wrappers.splice(wrappers.indexOf(wrapper), 1)
  signInAs('7')
  await flushPromises()
  expect(auth.currentUserId).not.toHaveBeenCalled()
})

const draftKey = JSON.stringify(['7', 'blog', 'draft', ids.draft]), postKey = JSON.stringify(['7', 'blog', 'post', ids.post])
/** Browser storage holding a copy left by an earlier visit, optionally with a save that got no answer. */
function storedCopy(target: 'post' | 'draft', pending = false) {
  const storage = memoryStorage(), snapshot = { revision: 3, document: documentFixture('Unsent') }
  const baseRevision = target === 'post' ? '1' : null
  const flight: SaveFlight = { requestId: ids.request, target: target === 'post' ? { kind: 'post', postId: ids.post } : { kind: 'draft', draftSessionId: ids.draft },
    requested: snapshot, expectedRevision: baseRevision, mode: { kind: 'automatic', editSession: 'earlier-visit' }, ...(target === 'draft' ? { creation: { category: 'journal' } } : {}) }
  void storage.write(target === 'post' ? postKey : draftKey, { version: 1, baseRevision, snapshot }, pending ? { kind: 'begin', flight } : undefined)
  hoisted.storage = () => storage
  return storage
}
const discard = (wrapper: VueWrapper) => wrapper.findAll('.editor-notice button').find(button => button.text() === 'Discard them')

it.each([['a restored copy', false], ['a restored copy with an unanswered save', true]])('restored changes wait for an edit before the first automatic save: %s', async (_, pending) => {
  const flights: SaveFlight[] = []
  hoisted.transport = async flight => { flights.push(flight); return postFixture(flight.requested.document, '2') }
  storedCopy('post', pending)
  // Timers are fake from the start, so a save the page schedules while it opens is counted too.
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'setInterval', 'clearInterval', 'Date'] })
  const { owner } = await mountEditor(markRaw(postFixture()))
  expect(owner.recovered.value).toBe(true)
  await vi.advanceTimersByTimeAsync(60_000)
  await flushPromises()
  expect(flights).toHaveLength(0)
  owner.editMetadata({ summary: 'Touched' })
  await waitForAutomaticSave()
  expect(flights).toHaveLength(1)
})

it('shows restored changes with Discard them, which loads the last saved draft', async () => {
  hoisted.transport = vi.fn()
  const storage = storedCopy('post')
  const { wrapper } = await mountEditor(markRaw(postFixture()))
  expect(wrapper.find('.editor-notice > span').text()).toBe('Unsaved changes from this browser were restored.')
  expect(wrapper.find('.editor-status').text()).not.toContain('Recovered')
  await discard(wrapper)!.trigger('click')
  await flushPromises()
  expect(getPostDocument).toHaveBeenCalledExactlyOnceWith(ids.post)
  expect(wrapper.emitted('restored')).toEqual([[postFixture(documentFixture('Saved on the server'), '2')]])
  expect(await storage.read(postKey)).toBeUndefined()
})

it('Discard them on a post that was never saved starts an empty draft', async () => {
  hoisted.transport = vi.fn()
  const storage = storedCopy('draft')
  const { wrapper, owner } = await mountEditor()
  expect(owner.snapshot.value.document.body).toBe('Unsent')
  await discard(wrapper)!.trigger('click')
  await flushPromises()
  expect(getPostDocument).not.toHaveBeenCalled()
  expect(wrapper.emitted('restored')).toEqual([[undefined]])
  expect(await storage.read(draftKey)).toBeUndefined()
})

it('a restored copy with an unanswered save offers Retry instead of Discard them', async () => {
  hoisted.transport = vi.fn()
  storedCopy('post', true)
  const { wrapper } = await mountEditor(markRaw(postFixture()))
  expect(discard(wrapper)).toBeUndefined()
  expect(named(wrapper, 'Retry')).toBeDefined()
  expect(wrapper.find('.save-status').text()).toBe('Not saved: the server did not respond.')
})

it('a discarded copy is not saved automatically when loading the saved draft fails', async () => {
  const flights: SaveFlight[] = []
  hoisted.transport = async flight => { flights.push(flight); return postFixture(flight.requested.document, '2') }
  const storage = storedCopy('post')
  vi.mocked(getPostDocument).mockRejectedValueOnce(new Error('Service unavailable'))
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'setInterval', 'clearInterval', 'Date'] })
  const { wrapper, owner } = await mountEditor(markRaw(postFixture()))
  owner.editMetadata({ summary: 'Touched' })
  await discard(wrapper)!.trigger('click')
  await flushPromises()
  expect(wrapper.emitted('restored')).toBeUndefined()
  expect(notice(wrapper)).toBe('Service unavailable')
  await vi.advanceTimersByTimeAsync(60_000)
  await flushPromises()
  expect(flights).toHaveLength(0)
  expect(await storage.read(postKey)).toBeUndefined()
})

it('Discard them removes the copy when the text was already changed back to the saved draft', async () => {
  hoisted.transport = vi.fn()
  const storage = memoryStorage(), document = { ...postFixture().document, metadata: { ...postFixture().document.metadata, summary: 'Unsent' } }
  void storage.write(postKey, { version: 1, baseRevision: '1', snapshot: { revision: 3, document } })
  hoisted.storage = () => storage
  const { wrapper, owner } = await mountEditor(markRaw(postFixture()))
  expect(owner.recovered.value).toBe(true)
  owner.editMetadata({ summary: '' })
  expect(owner.dirty.value).toBe(false)
  await discard(wrapper)!.trigger('click')
  await flushPromises()
  expect(wrapper.emitted('restored')).toHaveLength(1)
  expect(await storage.read(postKey)).toBeUndefined()
})

it('a version restore that keeps local text during a composition keeps its browser copy and automatic save', async () => {
  const flights: SaveFlight[] = [], storage = memoryStorage()
  hoisted.transport = async flight => { flights.push(flight); return postFixture(flight.requested.document, '4') }
  hoisted.storage = () => storage
  vi.stubGlobal('confirm', vi.fn(() => true))
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'setInterval', 'clearInterval', 'Date'] })
  const { wrapper, owner } = await mountEditor(markRaw(postFixture()))
  owner.editMetadata({ summary: 'Typed here' }); await owner.flushRecovery()
  await wrapper.findAll('.editor-status button').find(button => button.text() === 'Versions')!.trigger('click')
  composingNow = true
  wrapper.findComponent({ name: 'ManagedVersionsDialog' }).vm.$emit('restore', '2')
  await flushPromises()
  composingNow = false
  expect(notice(wrapper)).toBe('Version restored. Later local changes were kept; reopen the article to review them.')
  expect((await storage.read(postKey) as { snapshot: { document: { metadata: { summary: string } } } } | undefined)?.snapshot.document.metadata.summary).toBe('Typed here')
  await vi.advanceTimersByTimeAsync(60_000)
  await flushPromises()
  expect(flights.map(flight => flight.requested.document.metadata.summary)).toEqual(['Typed here'])
})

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

/** A published post whose saved draft matches the live post, or differs from it. */
function publishedState(draftDiffers: boolean, body = 'Draft text', revision = '1'): PostDocumentState {
  return { ...postFixture(documentFixture(body), revision), publishedRevision: '1', liveVersion: 3,
    status: { state: 'published', draftDiffers, liveChanged: false, scheduledFor: null, draftSavedAt: 100, live: { version: 3, publishedAt: 100, publishedBy: null } } }
}
const statusPill = (wrapper: VueWrapper) => wrapper.findComponent({ name: 'PostStatusPill' })

it('Discard changes saves unsaved text first and reloads the live text', async () => {
  const order: string[] = [], flights: SaveFlight[] = []
  hoisted.transport = async flight => { order.push('save'); flights.push(flight); return { ...publishedState(true, '', '2'), document: flight.requested.document } }
  const live = publishedState(false, 'Live text', '3')
  vi.mocked(discardPostDraft).mockImplementation(async () => { order.push('discard'); return live })
  const { wrapper, owner } = await mountEditor(markRaw(publishedState(true)))
  owner.editMetadata({ summary: 'Typed just now' })
  statusPill(wrapper).vm.$emit('discard')
  await flushPromises()
  expect(order).toEqual(['save', 'discard'])
  expect(flights.map(flight => flight.mode?.kind)).toEqual(['explicit'])
  expect(flights[0]!.requested.document.metadata.summary).toBe('Typed just now')
  expect(discardPostDraft).toHaveBeenCalledExactlyOnceWith(ids.post, '2')
  expect(wrapper.emitted('restored')).toEqual([[live]])
})

it('Discard changes on a saved draft sends only the discard', async () => {
  hoisted.transport = vi.fn()
  const live = publishedState(false, 'Live text', '2')
  vi.mocked(discardPostDraft).mockResolvedValue(live)
  const { wrapper } = await mountEditor(markRaw(publishedState(true)))
  statusPill(wrapper).vm.$emit('discard')
  await flushPromises()
  expect(hoisted.transport).not.toHaveBeenCalled()
  expect(discardPostDraft).toHaveBeenCalledExactlyOnceWith(ids.post, '1')
  expect(wrapper.emitted('restored')).toEqual([[live]])
})

it('Publish changes is disabled when the published post has no changes', async () => {
  hoisted.transport = vi.fn()
  const { wrapper, owner } = await mountEditor(markRaw(publishedState(false)))
  const primary = () => wrapper.get('.document-actions button.primary')
  expect(primary().text()).toBe('Publish changes')
  expect(primary().attributes('disabled')).toBeDefined()
  owner.editMetadata({ summary: 'A new line' }); await flushPromises()
  expect(primary().attributes('disabled')).toBeUndefined()
  const differing = await mountEditor(markRaw(publishedState(true)))
  expect(differing.wrapper.get('.document-actions button.primary').attributes('disabled')).toBeUndefined()
})

it('shows no status for a new post, and the saved status after the first save', async () => {
  hoisted.transport = async flight => located(flight)
  const { wrapper, owner } = await mountEditor()
  expect(statusPill(wrapper).exists()).toBe(false)
  expect(wrapper.get('.document-actions button.primary').text()).toBe('Publish now')
  owner.editMetadata({ title: 'Night market' })
  await clickSave(wrapper)
  expect(statusPill(wrapper).props('status')).toEqual(postFixture().status)
})

it("shows a file post's status before its first save", async () => {
  const status = publishedState(true).status
  const file = markRaw({ location: { space: 'blog', category: 'journal', slug: 'story' }, document: postFixture().document, sourceHash: 'captured', status })
  const { wrapper } = await mountEditor(undefined, file)
  expect(statusPill(wrapper).props('status')).toEqual(status)
  expect(wrapper.get('.document-actions button.primary').text()).toBe('Publish changes')
})

it('View changes opens the draft compared with the live post', async () => {
  hoisted.transport = vi.fn()
  const comparison = { liveSource: 'Live', draftSource: 'Draft', liveVersion: 3, liveChanged: false, baseSource: null, baseVersion: null }
  vi.mocked(getLiveComparison).mockResolvedValue(comparison)
  const { wrapper } = await mountEditor(markRaw(publishedState(true)))
  statusPill(wrapper).vm.$emit('view')
  await flushPromises()
  expect(getLiveComparison).toHaveBeenCalledExactlyOnceWith(ids.post)
  const dialog = wrapper.findComponent({ name: 'LiveComparisonDialog' })
  expect(dialog.props()).toMatchObject({ comparison, mode: 'draft' })
  dialog.vm.$emit('publish'); await flushPromises()
  expect(wrapper.findComponent({ name: 'LiveComparisonDialog' }).exists()).toBe(false)
  expect(wrapper.find('.publish-article-title').exists()).toBe(true)
})

it('View changes first sends an edit made a second earlier, so the draft column holds the text on screen', async () => {
  const order: string[] = [], flights: SaveFlight[] = []
  hoisted.transport = async flight => { order.push('save'); flights.push(flight); return { ...publishedState(true, '', '2'), document: flight.requested.document } }
  vi.mocked(getLiveComparison).mockImplementation(async () => { order.push('compare'); return { liveSource: 'Live', draftSource: 'Typed just now', liveVersion: 3, liveChanged: false, baseSource: null, baseVersion: null } })
  const { wrapper, owner } = await mountEditor(markRaw(publishedState(true)))
  vi.useFakeTimers()
  owner.editMetadata({ summary: 'Typed just now' })
  await vi.advanceTimersByTimeAsync(1_000)
  statusPill(wrapper).vm.$emit('view')
  await vi.advanceTimersByTimeAsync(0); await flushPromises()
  expect(order).toEqual(['save', 'compare'])
  expect(flights.map(flight => flight.mode?.kind)).toEqual(['automatic'])
  expect(flights[0]!.requested.document.metadata.summary).toBe('Typed just now')
  expect(wrapper.findComponent({ name: 'LiveComparisonDialog' }).exists()).toBe(true)
})

it('View changes still opens the comparison when sending the waiting edit fails', async () => {
  hoisted.transport = async () => { throw new TypeError('Failed to fetch') }
  vi.mocked(getLiveComparison).mockResolvedValue({ liveSource: 'Live', draftSource: 'Draft', liveVersion: 3, liveChanged: false, baseSource: null, baseVersion: null })
  const { wrapper, owner } = await mountEditor(markRaw(publishedState(true)))
  owner.editMetadata({ summary: 'Not sent' })
  statusPill(wrapper).vm.$emit('view')
  await flushPromises()
  expect(getLiveComparison).toHaveBeenCalledExactlyOnceWith(ids.post)
  expect(wrapper.findComponent({ name: 'LiveComparisonDialog' }).exists()).toBe(true)
})

it('has no Attachments button', async () => {
  hoisted.transport = vi.fn()
  const { wrapper } = await mountEditor(markRaw(postFixture()))
  expect(wrapper.findAll('.managed-rail button').map(button => button.attributes('aria-label'))).toEqual(['Posts', 'Editor', 'Article settings', 'Change theme'])
})

it('an open publish dialog cannot publish while signed out', async () => {
  const { wrapper, flights } = await signedOut(answers('lost', 'signed_out'), async wrapper => {
    await wrapper.get('.document-actions button.primary').trigger('click')
    await vi.advanceTimersByTimeAsync(10_000); await flushPromises()
  })
  const publish = wrapper.findAll('.stub-dialog .modal-actions button').find(button => button.text() === 'Publish now')!
  expect(publish.attributes('disabled')).toBeDefined()
  await publish.trigger('click'); await flushPromises()
  expect(flights).toHaveLength(2)
})
