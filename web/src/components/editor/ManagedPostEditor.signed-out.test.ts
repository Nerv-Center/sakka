/** ManagedPostEditor: the signed-out dialog, and how the page shows it is signed out once the dialog is closed. */
import { afterEach, expect, it, vi } from 'vitest'
import { flushPromises, type VueWrapper } from '@vue/test-utils'
import { markRaw } from 'vue'
import { SignedOutError } from '../../api/http-error'
import { answers, api, auth, hoisted, mountEditor, people, signInAs, waitForAutomaticSave } from './ManagedPostEditor.test-support'
import { deferred, memoryStorage, postFixture } from '../../composables/visual-post/test-fixtures'
import type { SignedInUser } from '../../composables/useAuth'
import { formatTime } from '../../utils/time-format'
import { PostFileTestWorker } from '../../../test/post-file-test-worker'
import type { DocumentDraft } from '../../editor/visual/document-types'
import type { DocumentFileMessage } from '../../editor/visual/types'
// Loaded here, where the mocks below apply, before the helpers mount it.
import './ManagedPostEditor.vue'

vi.mock('../../router', () => ({ router: { push: vi.fn(async () => {}) } }))
vi.mock('../../composables/useAuth', async () => (await import('./ManagedPostEditor.test-support')).mocks.auth)
vi.mock('../../composables/useVisualPostDocument', async importOriginal => (await import('./ManagedPostEditor.test-support')).mocks.visualDocument(await importOriginal()))
vi.mock('../../api/post-documents', async importOriginal => ({ ...await importOriginal<typeof import('../../api/post-documents')>(), ...(await import('./ManagedPostEditor.test-support')).api }))
vi.mock('../../api/client', async importOriginal => (await import('./ManagedPostEditor.test-support')).mocks.client(await importOriginal()))

const savedBody = 'The boats came in before six.'
const saved = () => markRaw(postFixture({ ...postFixture().document, body: savedBody }))
/** Mounts a saved post with the signed-out dialog drawn, and a browser copy kept in memory the test can read. */
async function mountPost() {
  const storage = memoryStorage()
  hoisted.storage = () => storage
  vi.stubGlobal('open', vi.fn())
  const mounted = await mountEditor(saved(), undefined, ['SignedOutDialog', 'SignedInAccounts', 'SourceDiff'])
  vi.useFakeTimers()
  return { ...mounted, storage }
}
/** Types into the body and lets the automatic save run with the answers already set up. */
async function type(owner: Awaited<ReturnType<typeof mountPost>>['owner'], body: string) {
  const { revision, document } = owner.session.snapshot()
  const applied = owner.session.transact({ baseRevision: revision, origin: 'source', historyGroup: 'typing', selection: { anchor: 0, head: 0, affinity: 'after' },
    edits: [{ range: { from: 0, to: new TextEncoder().encode(document.body).length }, expected: document.body, insert: body }] })
  expect(applied).not.toMatchObject({ kind: 'rejected' })
  await waitForAutomaticSave()
}
const dialog = (wrapper: VueWrapper) => wrapper.findComponent({ name: 'SignedOutDialog' })
const dialogText = (wrapper: VueWrapper, selector: string) => dialog(wrapper).findAll(selector).map(found => found.text())
const click = async (wrapper: VueWrapper, selector: string, label: string) => { await wrapper.findAll(selector).find(found => found.text() === label)!.trigger('click'); await flushPromises() }
/** Answers who is signed in with each lookup in turn. */
function lookups(...users: (Promise<SignedInUser | null> | SignedInUser | null)[]) { auth.currentUser = vi.fn(async () => users.shift() ?? null) }

it('opens the dialog when a save finds another user signed in, names them, and keeps the text and its browser copy', async () => {
  const flights = answers('user_changed')
  lookups(people[8]!)
  const { wrapper, owner, storage } = await mountPost()
  await type(owner, 'The boats came in before six. Cod went first.')
  expect(flights).toHaveLength(1)
  expect(dialog(wrapper).get('h2').text()).toBe('Another user is signed in')
  expect(dialogText(wrapper, '.signed-out-account .who')).toEqual(['Signed in nowJonas Berg@jberg', 'Sign in asAda@ada'])
  expect(dialogText(wrapper, '.signed-out-figures dd')).toEqual(['+3words', formatTime(owner.copiedAt.value! / 1000, 'en')])
  expect(dialogText(wrapper, '.diff-line.added .diff-text')).toEqual(['The boats came in before six. Cod went first.'])
  expect(owner.snapshot.value.document.body).toBe('The boats came in before six. Cod went first.')
  expect(storage.records().map(record => record.snapshot.document.body)).toEqual(['The boats came in before six. Cod went first.'])
  expect(wrapper.get('.signed-out-state').text()).toBe('Another user signed in')
})

it('counts a changed title as a setting not saved, with its saved and current value and no text comparison', async () => {
  const flights = answers('signed_out')
  const { wrapper, owner } = await mountPost()
  owner.editMetadata({ title: 'Notes from the north harbour' }); await waitForAutomaticSave()
  expect(flights).toHaveLength(1)
  expect(dialogText(wrapper, '.signed-out-figures dd')[0]).toBe('1 setting')
  expect(dialogText(wrapper, '.signed-out-setting dt')).toEqual(['Article title'])
  expect(dialogText(wrapper, '.signed-out-setting .was')).toEqual(['Title'])
  expect(dialogText(wrapper, '.signed-out-setting .now')).toEqual(['Notes from the north harbour'])
  expect(dialog(wrapper).find('.diff-unified').exists()).toBe(false)
})

/** A post opened from a file: its front matter has a comment and a key the editor does not know. */
const fileDocument = (): DocumentDraft => ({ frontmatter: { raw: '---\ntitle = "Harbour notes"\ndate = "2026-11-01"\n# Keep this\ncustom = "untouched"\n---', bodySeparator: '\n' },
  body: 'Opened from the file.', tableSources: [],
  metadata: { title: 'Harbour notes', tags: [], summary: '', byline: '', draft: false, date: '2026-11-01', publishAt: null, visibility: 'public', sticky: false, parentCategory: null, parentSlug: null, license: null, cover: null } })

/**
 * Builds post files with the real module and records each file the page saves, its name and its text. The spies
 * replace browser calls every later test would otherwise inherit, so they are restored after each test.
 */
function captureSaves() {
  vi.stubGlobal('Worker', PostFileTestWorker)
  const saves: { name: string; text: Promise<string> }[] = []
  vi.spyOn(URL, 'createObjectURL').mockImplementation(blob => { saves.push({ name: '', text: (blob as Blob).text() }); return 'blob:file' })
  vi.spyOn(URL, 'revokeObjectURL').mockImplementation(() => {})
  vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(function (this: HTMLAnchorElement) { saves.at(-1)!.name = this.download })
  return saves
}
afterEach(() => { vi.restoreAllMocks() })

it('downloads the post file in this tab, with a changed setting in its front matter and its comment and unknown key kept', async () => {
  const saves = captureSaves()
  const flights = answers('signed_out')
  hoisted.storage = () => memoryStorage()
  const { wrapper, owner } = await mountEditor(undefined, markRaw({ location: { space: 'blog', category: 'journal', slug: 'harbour-notes' }, document: fileDocument(), sourceHash: 'source' }),
    ['SignedOutDialog', 'SignedInAccounts', 'SourceDiff'])
  vi.useFakeTimers()
  owner.editMetadata({ summary: 'Cod first, then herring.' }); await waitForAutomaticSave()
  expect(flights).toHaveLength(1)
  await click(wrapper, '.signed-out-dialog button', 'Download')
  await vi.waitFor(() => expect(saves).toHaveLength(1))
  expect(saves[0]!.name).toBe('harbour-notes.typ')
  expect(await saves[0]!.text).toBe('---\nsummary = "Cod first, then herring."\ntitle = "Harbour notes"\ndate = "2026-11-01"\n# Keep this\ncustom = "untouched"\n---\nOpened from the file.')
  await flushPromises()
  expect(dialog(wrapper).find('.signed-out-note').exists()).toBe(false)
})

it('runs one download at a time: Download is disabled until the file is saved', async () => {
  const saves = captureSaves()
  // Each worker holds its answer until the test releases it, so the second click lands while the first runs.
  const release = deferred<void>()
  let started = 0
  vi.stubGlobal('Worker', class extends PostFileTestWorker {
    constructor() { super(); started++ }
    override postMessage(message: DocumentFileMessage) { void release.promise.then(() => super.postMessage(message)) }
  })
  answers('signed_out')
  hoisted.storage = () => memoryStorage()
  const { wrapper, owner } = await mountEditor(undefined, markRaw({ location: { space: 'blog', category: 'journal', slug: 'harbour-notes' }, document: fileDocument(), sourceHash: 'source' }),
    ['SignedOutDialog', 'SignedInAccounts', 'SourceDiff'])
  vi.useFakeTimers()
  owner.editMetadata({ summary: 'Cod first, then herring.' }); await waitForAutomaticSave()
  const download = () => dialog(wrapper).findAll('button').find(button => button.text() === 'Download')!
  await download().trigger('click')
  await download().trigger('click')
  expect(download().attributes('disabled')).toBeDefined()
  release.resolve()
  await vi.waitFor(() => expect(saves).toHaveLength(1))
  await flushPromises()
  expect(started).toBe(1)
  expect(saves).toHaveLength(1)
  expect(download().attributes('disabled')).toBeUndefined()
})

it('downloads the body alone, and logs why, when the post file cannot be built', async () => {
  const saves = captureSaves()
  const logged = vi.spyOn(console, 'error').mockImplementation(() => {})
  answers('signed_out')
  hoisted.storage = () => memoryStorage()
  // The server refuses front matter without a date, so no post file can be built from it.
  const undated = { ...fileDocument(), frontmatter: { raw: '---\ntitle = "Harbour notes"\n---', bodySeparator: '\n' } }
  const { wrapper, owner } = await mountEditor(undefined, markRaw({ location: { space: 'blog', category: 'journal', slug: 'harbour-notes' }, document: undated, sourceHash: 'source' }),
    ['SignedOutDialog', 'SignedInAccounts', 'SourceDiff'])
  vi.useFakeTimers()
  owner.editMetadata({ summary: 'Cod first, then herring.' }); await waitForAutomaticSave()
  await click(wrapper, '.signed-out-dialog button', 'Download')
  await vi.waitFor(() => expect(saves).toHaveLength(1))
  expect(saves[0]!.name).toBe('harbour-notes.typ')
  expect(await saves[0]!.text).toBe('Opened from the file.')
  expect(logged).toHaveBeenCalledWith('The post file could not be built; saving the body only.', new Error('Invalid post frontmatter'))
})

it('says the download has the text only after such a download, until the dialog closes', async () => {
  const saves = captureSaves()
  vi.spyOn(console, 'error').mockImplementation(() => {})
  answers('signed_out')
  hoisted.storage = () => memoryStorage()
  const undated = { ...fileDocument(), frontmatter: { raw: '---\ntitle = "Harbour notes"\n---', bodySeparator: '\n' } }
  const { wrapper, owner } = await mountEditor(undefined, markRaw({ location: { space: 'blog', category: 'journal', slug: 'harbour-notes' }, document: undated, sourceHash: 'source' }),
    ['SignedOutDialog', 'SignedInAccounts', 'SourceDiff'])
  vi.useFakeTimers()
  owner.editMetadata({ summary: 'Cod first, then herring.' }); await waitForAutomaticSave()
  expect(dialog(wrapper).find('.signed-out-note').exists()).toBe(false)
  await click(wrapper, '.signed-out-dialog button', 'Download')
  await vi.waitFor(() => expect(saves).toHaveLength(1))
  await flushPromises()
  const note = dialog(wrapper).get('.modal-actions .signed-out-note')
  expect(note.text()).toBe('The download has the text only. The settings could not be added to the file.')
  expect(note.attributes('role')).toBe('status')
  await click(wrapper, '.signed-out-dialog button', 'Keep writing')
  await wrapper.get('button.signed-out-state').trigger('click'); await flushPromises()
  expect(dialog(wrapper).get('h2').text()).toBe('You are signed out')
  expect(dialog(wrapper).find('.signed-out-note').exists()).toBe(false)
})

it('closes once the author signs in again and sends the save it held', async () => {
  const flights = answers('signed_out')
  const { wrapper, owner } = await mountPost()
  await type(owner, 'Held while signed out')
  expect(dialog(wrapper).get('h2').text()).toBe('You are signed out')
  expect(dialogText(wrapper, '.signed-out-account .caption')).toEqual(['Sign in as'])
  await click(wrapper, '.signed-out-dialog button', 'Sign in')
  expect(window.open).toHaveBeenCalledExactlyOnceWith('/login', '_blank', 'noopener')
  signInAs('7'); await flushPromises(); await waitForAutomaticSave()
  expect(dialog(wrapper).exists()).toBe(false)
  expect(flights.map(flight => flight.requested.document.body)).toEqual(['Held while signed out', 'Held while signed out'])
  expect(wrapper.get('.save-status').text()).toBe('Saved')
  expect(wrapper.find('.managed-editor.signed-out').exists()).toBe(false)
})

it('opens no dialog while the check on returning to the tab waits or after it fails, and opens it when it finds another user', async () => {
  answers()
  const waiting = deferred<SignedInUser | null>()
  lookups(waiting.promise, people[8]!)
  const { wrapper } = await mountPost()
  window.dispatchEvent(new Event('focus')); await flushPromises()
  expect(dialog(wrapper).exists()).toBe(false)
  waiting.resolve(null); await flushPromises()
  expect(dialog(wrapper).exists()).toBe(false)
  expect(wrapper.get('.save-status').text()).toBe('Saved')
  window.dispatchEvent(new Event('focus')); await flushPromises()
  expect(dialog(wrapper).get('h2').text()).toBe('Another user is signed in')
  expect(dialogText(wrapper, '.signed-out-account .caption')).toEqual(['Signed in now', 'Sign in as'])
  expect(auth.currentUser).toHaveBeenCalledTimes(2)
  // Nothing on the page is unsaved.
  expect(dialog(wrapper).get('.signed-out-saved').text()).toBe('All changes are saved.')
})

it('after Keep writing marks the page signed out, and the header state opens the dialog again', async () => {
  answers('signed_out')
  const { wrapper, owner } = await mountPost()
  await type(owner, 'Typed after the session ended')
  await click(wrapper, '.signed-out-dialog button', 'Keep writing')
  expect(dialog(wrapper).exists()).toBe(false)
  expect(wrapper.find('.managed-editor.signed-out').exists()).toBe(true)
  const avatar = wrapper.get('.author-avatar')
  expect(avatar.classes()).toContain('signed-out')
  expect(avatar.attributes('title')).toBe('Signed out')
  expect(avatar.find('.author-badge').exists()).toBe(true)
  const savedAt = formatTime(owner.saved.value!.status.draftSavedAt!, 'en')
  expect(wrapper.findAll('.editor-status > span').map(found => found.text()).slice(0, 2)).toEqual([`Not saved since ${savedAt}`, `Copy in this browser ${formatTime(owner.copiedAt.value! / 1000, 'en')}`])
  // Typing goes on; the dialog stays closed.
  await type(owner, 'Typed after the session ended, and more')
  expect(dialog(wrapper).exists()).toBe(false)
  await wrapper.get('button.signed-out-state').trigger('click'); await flushPromises()
  expect(dialog(wrapper).get('h2').text()).toBe('You are signed out')
  expect(dialogText(wrapper, '.diff-line.added .diff-text')).toEqual(['Typed after the session ended, and more'])
})

it('opens again when the page finds another user after it was signed out, and not on a second refusal', async () => {
  answers('signed_out')
  api.getPostVersions.mockRejectedValue(new SignedOutError())
  const { wrapper, owner } = await mountPost()
  await type(owner, 'Typed after the session ended')
  await click(wrapper, '.signed-out-dialog button', 'Keep writing')
  // Article settings loads the version counts, which the gate refuses while signed out.
  await wrapper.get('button[aria-label="Article settings"]').trigger('click'); await flushPromises()
  expect(dialog(wrapper).exists()).toBe(false)
  wrapper.findComponent({ name: 'ManagedArticleSettings' }).vm.$emit('close'); await flushPromises()
  signInAs('8'); await flushPromises()
  expect(dialog(wrapper).get('h2').text()).toBe('Another user is signed in')
  expect(dialogText(wrapper, '.signed-out-account .who')[0]).toBe('Signed in nowJonas Berg@jberg')
  expect(wrapper.get('.author-avatar').attributes('title')).toBe('Another user signed in')
})

it('says when only this tab holds the copy of the text', async () => {
  answers('signed_out')
  const { wrapper, owner, storage } = await mountPost()
  await type(owner, 'Typed after the session ended')
  storage.write = async () => { throw new Error('Quota exceeded') }
  await type(owner, 'Typed with storage full')
  expect(dialogText(wrapper, '.signed-out-figures dd')[1]).toBe('Only in this tab')
  expect(wrapper.findAll('.editor-status > span')[1]!.text()).toBe('Copy only in this tab')
})

it('opens no dialog for the sign-out the author asked for', async () => {
  answers()
  api.getPostVersions.mockRejectedValue(new SignedOutError())
  const { wrapper } = await mountPost()
  ;(wrapper.vm as unknown as { stopForSignOut(): void }).stopForSignOut()
  await wrapper.get('button[aria-label="Article settings"]').trigger('click'); await flushPromises()
  expect(api.getPostVersions).toHaveBeenCalledTimes(1)
  expect(dialog(wrapper).exists()).toBe(false)
})
