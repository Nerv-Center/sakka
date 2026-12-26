/**
 * Shared setup for the ManagedPostEditor tests: the mocked collaborators, the stub writing editor and
 * the mount and save helpers. Each test file routes its `vi.mock` calls here, so one state object serves
 * both the mocks and the tests.
 */
import { afterEach, expect, vi } from 'vitest'
import { flushPromises, shallowMount, type VueWrapper } from '@vue/test-utils'
import { defineComponent, h, ref } from 'vue'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import type { SaveFlight, PostDocumentState } from '../../editor/visual/save-flight'
import type { VisualPostDocument } from '../../composables/useVisualPostDocument'
import { createRecoveryStore, type RecoveryStorage } from '../../editor/visual/recovery'
import { documentFixture, ids, memoryStorage, postFixture } from '../../composables/visual-post/test-fixtures'
import { SignedOutError, UserChangedError } from '../../api/http-error'
import type { SignedInUser } from '../../composables/useAuth'

export const hoisted = { transport: undefined as unknown as (flight: SaveFlight) => Promise<PostDocumentState>, storage: undefined as undefined | (() => RecoveryStorage) }
/** `composing`: whether the stub writing editor reports an open input-method composition. */
export const editorStub = { composing: false }
export const auth = { loadUser: (() => {}) as () => Promise<void>, currentUser: (() => {}) as () => Promise<SignedInUser | null> }
/** `post`: what the server holds, the post the page was opened with unless a test replaces it. */
export const server = { post: undefined as PostDocumentState | undefined }
/** The post-documents calls the page makes, as the mocked module returns them. */
export const api = {
  getPostDocument: vi.fn(async () => server.post ?? postFixture(documentFixture('Saved on the server'), '2')),
  restorePostVersion: vi.fn(async () => postFixture(documentFixture('Restored version'), '3')),
  publishPostDocument: vi.fn(async () => ({ id: 'operation', status: 'succeeded', revision: 2, details: null })),
  unpublishPostDocument: vi.fn(async () => ({ id: 'operation', status: 'succeeded', revision: 2, details: null })),
  discardPostDraft: vi.fn(), getLiveComparison: vi.fn(), getPostVersions: vi.fn(),
  deletePostDocument: vi.fn(async () => ({ id: 'operation', status: 'succeeded', revision: 2, details: null })),
  movePostDocument: vi.fn(async (postId: string, revision: string, category: string, slug: string) => {
    const saved = postFixture()
    if (postId !== saved.postId || revision !== saved.draftRevision) throw new Error('Document changed')
    return { ...saved, draftRevision: '2', location: { space: 'blog', category, slug } }
  }),
}
/** Module replacements for the `vi.mock` calls of each test file. */
export const mocks = {
  auth: { useAuth: () => auth },
  visualDocument: (original: typeof import('../../composables/useVisualPostDocument')) => ({ ...original, useVisualPostDocument: (options: Parameters<typeof original.useVisualPostDocument>[0]) =>
    original.useVisualPostDocument({ ...options, recovery: createRecoveryStore((hoisted.storage ?? memoryStorage)()), transport: flight => hoisted.transport(flight) }) }),
  preview: { createDocumentPreview: () => ({ state: ref({ status: 'idle' }), html: ref(''), compile() {}, invalidate() {}, setEnabled() {}, dispose() {} }) },
  refresh: { createTableRefresh: () => ({ states: ref({}), refresh() {}, dispose() {} }) },
  /** The page loads the editor preferences on mount; this answers with none, so no request leaves the test. */
  client: (original: typeof import('../../api/client')) => ({ ...original, getUserPreferences: async () => ({ preferences: {} }) }),
}

// The writing editor is replaced by a stub that renders the host's slots and exposes the calls the page makes on it.
const writing = defineComponent({ name: 'WritingEditor', inheritAttrs: false, setup(_, { expose, slots }) {
  expose({ settled: async () => {}, composing: () => editorStub.composing, selection: () => ({ anchor: 0, head: 0, affinity: 'after' }), undo() {}, redo() {}, focus() {} })
  return () => h('div', [slots.notices?.(), slots.head?.()])
} })
const dialog = defineComponent({ name: 'ManagedEditorDialog', props: { title: String, closeLabel: String }, emits: ['close'], setup(props, { slots, emit }) {
  return () => h('div', { class: 'stub-dialog' }, [slots.heading?.({ titleId: 'dialog-title' }) ?? h('h2', props.title), h('button', { class: 'close-button', 'aria-label': props.closeLabel, onClick: () => emit('close') }), slots.default?.()])
} })
const stubs = { WritingEditor: writing, ManagedEditorDialog: dialog, ScheduleDialog: false, ManagedEditorNotice: false, PostPageHeader: false, ReasonButton: false, ButtonTooltip: false, teleport: false, PublishDialog: false }
export const wrappers: VueWrapper[] = []
afterEach(() => { editorStub.composing = false; server.post = undefined; hoisted.storage = undefined; vi.useRealTimers(); wrappers.splice(0).forEach(wrapper => wrapper.unmount()); vi.unstubAllGlobals(); vi.unstubAllEnvs(); api.movePostDocument.mockClear(); api.getPostDocument.mockClear(); api.publishPostDocument.mockReset(); api.unpublishPostDocument.mockReset(); api.discardPostDraft.mockReset(); api.getLiveComparison.mockReset(); api.getPostVersions.mockReset() })
/**
 * `real` names child components to render instead of stubbing, such as ManagedArticleSettings when a test fills in its fields.
 * `props` replaces or adds page props, such as the draft id of a post opened from a file.
 */
export async function mountEditor(initial?: PostDocumentState, file?: { location: PostDocumentState['location']; document: PostDocumentState['document']; sourceHash: string; status?: PostDocumentState['status'] }, real: string[] = [], props: Record<string, unknown> = {}) {
  // Not imported at the top: the mock factories load this module, and what it imports from there skips the mocks.
  // Each test file imports the component itself first, so this returns that mocked copy.
  const { default: ManagedPostEditor } = await import('./ManagedPostEditor.vue')
  server.post = initial
  const wrapper = shallowMount(ManagedPostEditor, { props: { userId: '7', author: 'Ada', username: 'ada', space: 'blog', spaceName: 'Blog', category: 'journal',
    categories: [{ slug: 'journal', name: 'Journal' }], defaultLicense: 'CC BY 4.0', draftSessionId: ids.draft, ...(initial ? { initial } : {}), ...(file ? { file } : {}), ...props }, global: { stubs: { ...stubs, ...Object.fromEntries(real.map(name => [name, false])) }, plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })] } })
  wrappers.push(wrapper)
  await flushPromises()
  const owner = (wrapper.vm as unknown as { owner: VisualPostDocument }).owner
  return { wrapper, owner }
}
/** The page's own notice, apart from the notice of a live post changed outside the editor; empty when none shows. */
export function notice(wrapper: VueWrapper) {
  const own = wrapper.findComponent({ name: 'ManagedEditorNotice' })
  return own.exists() && own.find('.editor-notice').exists() ? own.get('.editor-notice').text() : ''
}
export async function clickSave(wrapper: VueWrapper) {
  await wrapper.findAll('button').find(button => button.text() === 'Save draft')!.trigger('click')
  await flushPromises()
}
/** Mounts with fake timers so a test can run the automatic save timer; `flushPromises` keeps its real scheduler. */
export async function mountWithFakeTimers() {
  const mounted = await mountEditor()
  vi.useFakeTimers()
  return mounted
}
export async function waitForAutomaticSave() {
  await vi.advanceTimersByTimeAsync(3_000)
  await flushPromises()
}
export const named = (wrapper: VueWrapper, name: string) => wrapper.findAll('.document-actions button').find(button => button.text() === name)
export const located = (flight: SaveFlight) => ({ ...postFixture(flight.requested.document), location: { space: 'blog', category: 'journal', slug: 'night-market' } })
/** Answers each save in turn: `lost` is no answer, `signed_out` a 401, `user_changed` a 401 naming another user, anything else a confirmed save. */
export function answers(...replies: ('lost' | 'signed_out' | 'user_changed' | 'saved')[]) {
  const flights: SaveFlight[] = []
  hoisted.transport = async flight => {
    const reply = replies[flights.push(flight) - 1] ?? 'saved'
    if (reply === 'lost') throw new TypeError('Failed to fetch')
    if (reply === 'signed_out') throw new SignedOutError()
    if (reply === 'user_changed') throw new UserChangedError()
    return located(flight)
  }
  return flights
}
/** Types a title, then lets the automatic save run with the given answers until the page shows it is signed out. */
export async function signedOut(flights: SaveFlight[], until: (wrapper: VueWrapper) => Promise<void>) {
  vi.stubGlobal('open', vi.fn())
  const mounted = await mountWithFakeTimers()
  mounted.owner.editMetadata({ title: 'Night market' })
  await waitForAutomaticSave()
  await until(mounted.wrapper)
  expect(mounted.wrapper.get('.signed-out-state').text()).toBe('Signed out')
  return { ...mounted, flights }
}
/** The first automatic save gets no response; its automatic retry finds the session ended. */
export const signedOutAfterRetry = () => signedOut(answers('lost', 'signed_out'), async () => { await vi.advanceTimersByTimeAsync(10_000); await flushPromises() })
/** Who signs in as each user id: the page's author is 7. */
export const people: Record<string, SignedInUser> = { 7: { id: '7', name: 'Ada', username: 'ada' }, 8: { id: '8', name: 'Jonas Berg', username: 'jberg' } }
export function signInAs(id: string | null) {
  auth.loadUser = vi.fn(async () => {})
  auth.currentUser = vi.fn(async () => id === null ? null : people[id] ?? { id, name: `User ${id}`, username: `user${id}` })
  window.dispatchEvent(new Event('focus'))
}
export const draftKey = JSON.stringify(['7', 'blog', 'draft', ids.draft]), postKey = JSON.stringify(['7', 'blog', 'post', ids.post])
/** Browser storage holding a copy left by an earlier visit, optionally with a save that got no answer and the text typed after it. */
export function storedCopy(target: 'post' | 'draft', pending = false, later?: string) {
  const storage = memoryStorage(), snapshot = { revision: 3, document: documentFixture('Unsent') }
  const baseRevision = target === 'post' ? '1' : null
  const flight: SaveFlight = { requestId: ids.request, target: target === 'post' ? { kind: 'post', postId: ids.post } : { kind: 'draft', draftSessionId: ids.draft },
    requested: snapshot, expectedRevision: baseRevision, mode: { kind: 'automatic', editSession: 'earlier-visit' }, ...(target === 'draft' ? { creation: { category: 'journal' } } : {}) }
  void storage.write(target === 'post' ? postKey : draftKey, { version: 1, baseRevision, snapshot: later === undefined ? snapshot : { revision: 4, document: documentFixture(later) } }, pending ? { kind: 'begin', flight } : undefined)
  hoisted.storage = () => storage
  return storage
}
