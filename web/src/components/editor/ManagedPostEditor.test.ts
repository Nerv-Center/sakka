import { afterEach, expect, it, vi } from 'vitest'
import { flushPromises, shallowMount, type VueWrapper } from '@vue/test-utils'
import { defineComponent, h, markRaw, ref } from 'vue'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import type { SaveFlight, PostDocumentState } from '../../editor/visual/save-flight'
import type { VisualPostDocument } from '../../composables/useVisualPostDocument'
import { ids, memoryStorage, postFixture } from '../../composables/visual-post/test-fixtures'
import ManagedPostEditor from './ManagedPostEditor.vue'
import { movePostDocument } from '../../api/post-documents'
import { HttpError, SignedOutError } from '../../api/http-error'

const hoisted = vi.hoisted(() => ({ transport: undefined as unknown as (flight: SaveFlight) => Promise<PostDocumentState> }))
const auth = vi.hoisted(() => ({ user: { value: null as { id: number } | null }, loadUser: async () => {} }))
vi.mock('../../composables/useAuth', () => ({ useAuth: () => auth }))
vi.mock('../../composables/useVisualPostDocument', async importOriginal => {
  const original = await importOriginal<typeof import('../../composables/useVisualPostDocument')>()
  const { createRecoveryStore } = await import('../../editor/visual/recovery')
  return { ...original, useVisualPostDocument: (options: Parameters<typeof original.useVisualPostDocument>[0]) =>
    original.useVisualPostDocument({ ...options, recovery: createRecoveryStore(memoryStorage()), transport: flight => hoisted.transport(flight) }) }
})
vi.mock('../../api/post-documents', async importOriginal => ({
  ...await importOriginal<typeof import('../../api/post-documents')>(),
  publishPostDocument: vi.fn(async () => ({ id: 'operation', status: 'succeeded', revision: 2, details: null })),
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
  expose({ settled: async () => {}, composing: () => false, selection: () => ({ anchor: 0, head: 0, affinity: 'after' }), undo() {}, redo() {}, focus() {} })
  return () => h('div', [slots.notices?.(), slots.head?.()])
} })
const dialog = defineComponent({ name: 'ManagedEditorDialog', setup(_, { slots }) { return () => h('div', slots.default?.()) } })
const stubs = { WritingEditor: writing, ManagedEditorDialog: dialog, ManagedEditorNotice: false, PostPageHeader: false }
const wrappers: VueWrapper[] = []
afterEach(() => { auth.user.value = null; vi.useRealTimers(); wrappers.splice(0).forEach(wrapper => wrapper.unmount()); vi.unstubAllGlobals(); vi.mocked(movePostDocument).mockClear() })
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
/** The first automatic save gets no response; its automatic retry finds the session ended. */
async function signedOutAfterRetry() {
  const flights: SaveFlight[] = []
  hoisted.transport = async flight => {
    flights.push(flight)
    if (flights.length === 1) throw new TypeError('Failed to fetch')
    if (flights.length === 2) throw new SignedOutError()
    return { ...postFixture(flight.requested.document), location: { space: 'blog', category: 'journal', slug: 'night-market' } }
  }
  const open = vi.fn(); vi.stubGlobal('open', open)
  const mounted = await mountWithFakeTimers()
  mounted.owner.editMetadata({ title: 'Night market' })
  await waitForAutomaticSave()
  expect(mounted.wrapper.find('.save-status').text()).toBe('Not saved: the server did not respond.')
  await vi.advanceTimersByTimeAsync(10_000)
  await flushPromises()
  expect(flights).toHaveLength(2)
  expect(mounted.wrapper.find('.save-status').text()).toBe('You are signed out. Sign in again to save.')
  await named(mounted.wrapper, 'Sign in')!.trigger('click')
  expect(open).toHaveBeenCalledExactlyOnceWith('/login', '_blank', 'noopener')
  return { ...mounted, flights }
}
function signInAs(id: number) {
  auth.loadUser = vi.fn(async () => { auth.user.value = { id } })
  window.dispatchEvent(new Event('focus'))
}

it('retries the pending save when the same user signs in again', async () => {
  const { wrapper, owner, flights } = await signedOutAfterRetry()
  signInAs(7)
  await flushPromises()
  expect(auth.loadUser).toHaveBeenCalledTimes(1)
  expect(owner.failure.value).toBeNull()
  await waitForAutomaticSave()
  expect(flights).toHaveLength(3)
  expect(flights[2]!.requested.document.metadata.title).toBe('Night market')
  expect(owner.saved.value?.document.metadata.title).toBe('Night market')
  expect(wrapper.find('.save-status').text()).toBe('Saved')
})

it('stays signed out when a different user signs in', async () => {
  const { wrapper, owner, flights } = await signedOutAfterRetry()
  signInAs(8)
  await flushPromises()
  expect(auth.loadUser).toHaveBeenCalledTimes(1)
  await vi.advanceTimersByTimeAsync(120_000)
  await flushPromises()
  expect(flights).toHaveLength(2)
  expect(owner.failure.value?.code).toBe('signed_out')
  expect(wrapper.find('.save-status').text()).toBe('You are signed out. Sign in again to save.')
  expect(named(wrapper, 'Save draft')!.attributes('disabled')).toBeDefined()
})

it('stops listening for sign-in after the page closes', async () => {
  const { wrapper } = await signedOutAfterRetry()
  wrapper.unmount(); wrappers.splice(wrappers.indexOf(wrapper), 1)
  signInAs(7)
  await flushPromises()
  expect(auth.loadUser).not.toHaveBeenCalled()
})
