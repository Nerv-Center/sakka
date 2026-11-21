/** ManagedPostEditor: the browser copy of a post opened from a file stays findable after a sign-out in another tab. */
import { expect, it, vi } from 'vitest'
import { markRaw } from 'vue'
import { fileDraftSession } from '../../editor/visual/recovery'
import { purgeRecoveryStorage } from '../../editor/visual/recovery-purge'
import { hoisted, mountEditor, wrappers } from './ManagedPostEditor.test-support'
import { documentFixture, memoryStorage } from '../../composables/visual-post/test-fixtures'
// Loaded here, where the mocks below apply, before the helpers mount it.
import './ManagedPostEditor.vue'

vi.mock('../../router', () => ({ router: { push: vi.fn(async () => {}) } }))
vi.mock('../../composables/useAuth', async () => (await import('./ManagedPostEditor.test-support')).mocks.auth)
vi.mock('../../composables/useVisualPostDocument', async importOriginal => (await import('./ManagedPostEditor.test-support')).mocks.visualDocument(await importOriginal()))
vi.mock('../../api/client', async importOriginal => (await import('./ManagedPostEditor.test-support')).mocks.client(await importOriginal()))

const location = { space: 'blog', category: 'journal', slug: 'harbour-notes' }
const file = () => markRaw({ location, document: markRaw(documentFixture('Opened from the file')), sourceHash: 'source' })
/** Opens the file post as the gateway does: the draft id comes from the user's salt in this browser. */
async function open() {
  const { id: draftSessionId, salt: draftSalt } = await fileDraftSession('7', location)
  return { draftSessionId, ...await mountEditor(undefined, file(), [], { draftSessionId, draftSalt }) }
}
/** Closes the post tab: the page unmounts and its owner is gone. */
async function close(wrapper: Awaited<ReturnType<typeof open>>['wrapper']) {
  wrapper.unmount(); wrappers.splice(wrappers.indexOf(wrapper), 1)
}

it('finds the copy it wrote again after a sign-out in another tab once the tab is opened again', async () => {
  localStorage.clear(); vi.stubGlobal('indexedDB', undefined)
  const storage = memoryStorage(); hoisted.storage = () => storage
  const first = await open()
  first.owner.editMetadata({ summary: 'Typed before the other tab signed out' }); await first.owner.flushRecovery()
  // The other tab signs out: every copy and every file draft salt in this browser is removed.
  storage.clear(); await purgeRecoveryStorage()
  await vi.waitFor(() => expect(storage.records().map(record => record.snapshot.document.metadata.summary)).toEqual(['Typed before the other tab signed out']))
  await close(first.wrapper)

  const second = await open()
  expect(second.draftSessionId).toBe(first.draftSessionId)
  expect(second.owner.recovered.value).toBe(true)
  expect(second.owner.snapshot.value.document.metadata.summary).toBe('Typed before the other tab signed out')
})

it('puts the salt back for a copy written after the sign-out, when the page had nothing unsaved at the time', async () => {
  localStorage.clear(); vi.stubGlobal('indexedDB', undefined)
  const storage = memoryStorage(); hoisted.storage = () => storage
  const first = await open()
  await purgeRecoveryStorage()
  first.owner.editMetadata({ summary: 'Typed after the other tab signed out' }); await first.owner.flushRecovery()
  await close(first.wrapper)

  const second = await open()
  expect(second.draftSessionId).toBe(first.draftSessionId)
  expect(second.owner.snapshot.value.document.metadata.summary).toBe('Typed after the other tab signed out')
})

it('keeps the copy in this tab only, and writes none, once another salt replaced the one its draft id comes from', async () => {
  localStorage.clear(); vi.stubGlobal('indexedDB', undefined)
  const storage = memoryStorage(); hoisted.storage = () => storage
  const first = await open()
  await purgeRecoveryStorage()
  // Another file post opened after the sign-out made a new salt for the same user.
  await fileDraftSession('7', { ...location, slug: 'another-post' })
  const replaced = localStorage.getItem('sakka:file-draft-salt:7')
  first.owner.editMetadata({ summary: 'Typed after another salt was made' }); await first.owner.flushRecovery()
  expect([first.owner.storageState.value, first.owner.copiedAt.value, storage.records()]).toEqual(['tab_only', null, []])
  expect(localStorage.getItem('sakka:file-draft-salt:7')).toBe(replaced)
})
