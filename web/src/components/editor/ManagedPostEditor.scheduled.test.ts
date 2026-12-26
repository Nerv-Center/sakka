/** ManagedPostEditor: saving a post that another tab scheduled in the meantime. */
import { expect, it, vi } from 'vitest'
import { flushPromises, type VueWrapper } from '@vue/test-utils'
import { markRaw } from 'vue'
import type { PostDocumentState } from '../../editor/visual/save-flight'
import { HttpError } from '../../api/http-error'
import { discardPostDraft } from '../../api/post-documents'
import { documentFixture, postFixture } from '../../composables/visual-post/test-fixtures'
import { api, clickSave, editorStub, hoisted, mountEditor, notice, server, waitForAutomaticSave } from './ManagedPostEditor.test-support'
import { missed, scheduledElsewhere, known, savingAutomatically, kinds } from './ManagedPostEditor.schedule-support'
// Loaded here, where the mocks below apply, before the helpers mount it.
import './ManagedPostEditor.vue'
vi.mock('../../composables/useAuth', async () => (await import('./ManagedPostEditor.test-support')).mocks.auth)
vi.mock('../../composables/useVisualPostDocument', async importOriginal => (await import('./ManagedPostEditor.test-support')).mocks.visualDocument(await importOriginal()))
vi.mock('../../api/post-documents', async importOriginal => ({ ...await importOriginal<typeof import('../../api/post-documents')>(), ...(await import('./ManagedPostEditor.test-support')).api }))
vi.mock('../../composables/visual-post/preview', async () => (await import('./ManagedPostEditor.test-support')).mocks.preview)
vi.mock('../../composables/visual-post/refresh', async () => (await import('./ManagedPostEditor.test-support')).mocks.refresh)
vi.mock('../../api/client', async importOriginal => (await import('./ManagedPostEditor.test-support')).mocks.client(await importOriginal()))

async function changeAddress(wrapper: VueWrapper) {
  await wrapper.find('button[aria-label="Article settings"]').trigger('click')
  wrapper.findComponent({ name: 'ManagedArticleSettings' }).vm.$emit('apply', { location: { category: 'journal', slug: 'night-market' }, metadata: {} })
  await flushPromises()
}

it('Save draft says when the post was scheduled in the meantime, and saving again includes the text', async () => {
  const { flights, schedule } = scheduledElsewhere()
  const { wrapper, owner } = await mountEditor(markRaw(postFixture()))
  owner.editMetadata({ summary: 'Unfinished' })
  await clickSave(wrapper)
  expect(known(flights)).toEqual([undefined])
  expect(schedule.savedRevision).toBe('1')
  expect(missed(wrapper)).toBe(true)
  await clickSave(wrapper)
  expect(known(flights)).toEqual([undefined, '1'])
  expect(schedule.savedRevision).toBe('2')
  expect(owner.saved.value?.schedule?.savedRevision).toBe(owner.saved.value?.draftRevision)
  expect(missed(wrapper)).toBe(false)
})

it('an address change that saves first says it, and saving again includes the text', async () => {
  const { flights, schedule, latest } = scheduledElsewhere()
  api.movePostDocument.mockImplementation(async (_postId, _revision, category, slug) => ({ ...latest(), location: { space: 'blog', category, slug } }))
  const { wrapper, owner } = await mountEditor(markRaw(postFixture()))
  owner.editMetadata({ summary: 'Unfinished' })
  await changeAddress(wrapper)
  expect(owner.saved.value?.location.slug).toBe('night-market')
  expect(missed(wrapper)).toBe(true)
  await clickSave(wrapper)
  expect(known(flights)).toEqual([undefined, '1'])
  expect(schedule.savedRevision).toBe('2')
  expect(missed(wrapper)).toBe(false)
})

it('an address change saves the text without scheduling it, and says so', async () => {
  const { flights, schedule, latest } = scheduledElsewhere()
  api.movePostDocument.mockImplementation(async (_postId, _revision, category, slug) => ({ ...latest(), location: { space: 'blog', category, slug } }))
  const { wrapper, owner } = await mountEditor(markRaw({ ...postFixture(), schedule: { ...schedule } }))
  owner.editMetadata({ summary: 'Half a sen' })
  await changeAddress(wrapper)
  expect(kinds(flights)).toEqual(['explicit'])
  expect(schedule.savedRevision).toBe('1')
  expect(missed(wrapper)).toBe(true)
})

it('says it after every automatic save, until a save includes the text', async () => {
  const { flights, schedule } = scheduledElsewhere()
  const { wrapper, owner } = await mountEditor(markRaw(postFixture()))
  vi.useFakeTimers()
  owner.editMetadata({ summary: 'Unfinished' })
  await waitForAutomaticSave()
  expect(missed(wrapper)).toBe(true)
  await clickSave(wrapper)
  expect(flights.map(flight => flight.mode?.kind)).toEqual(['automatic', 'explicit'])
  expect(known(flights)).toEqual([undefined, '1'])
  expect(schedule.savedRevision).toBe('2')
  expect(missed(wrapper)).toBe(false)
  owner.editMetadata({ summary: 'More' })
  await waitForAutomaticSave()
  expect(flights).toHaveLength(3)
  expect(missed(wrapper)).toBe(true)
})

it('says it when the answer to Save draft arrives only on the automatic retry', async () => {
  scheduledElsewhere()
  const answer = hoisted.transport
  let lost = true
  hoisted.transport = async flight => { if (lost) { lost = false; throw new TypeError('Failed to fetch') } return answer(flight) }
  const { wrapper, owner } = await mountEditor(markRaw(postFixture()))
  vi.useFakeTimers()
  owner.editMetadata({ summary: 'Unfinished' })
  await clickSave(wrapper)
  expect(owner.pendingSave.value?.mode?.kind).toBe('explicit')
  await waitForAutomaticSave()
  expect(owner.pendingSave.value).toBeFalsy()
  expect(missed(wrapper)).toBe(true)
})

it('cancelling the schedule takes the notice away', async () => {
  const { schedule } = scheduledElsewhere()
  const { wrapper, owner } = await mountEditor(markRaw(postFixture()))
  owner.editMetadata({ summary: 'Unfinished' })
  await clickSave(wrapper)
  expect(missed(wrapper)).toBe(true)
  vi.stubGlobal('fetch', vi.fn(async () => new Response(JSON.stringify({ ...schedule, version: '2', state: 'cancelled' }))))
  await wrapper.find('button[aria-label="Article settings"]').trigger('click')
  wrapper.findComponent({ name: 'ManagedArticleSettings' }).vm.$emit('cancel-schedule')
  await flushPromises()
  expect(missed(wrapper)).toBe(false)
  expect(notice(wrapper)).toBe('Schedule cancelled')
})

it('a restore whose answer has a schedule of the restored text tells the page that the author has not seen it', async () => {
  vi.stubGlobal('confirm', vi.fn(() => true))
  const { schedule } = scheduledElsewhere()
  const restored = { ...postFixture(documentFixture('Restored version'), '2'), schedule: { ...schedule, savedRevision: '2' } }
  api.restorePostVersion.mockResolvedValueOnce(restored)
  const { wrapper } = await mountEditor(markRaw(postFixture()))
  await wrapper.findAll('.editor-status button').find(button => button.text() === 'Versions')!.trigger('click')
  wrapper.findComponent({ name: 'ManagedVersionsDialog' }).vm.$emit('restore', { publishedVersion: 4 }); await flushPromises()
  expect(wrapper.emitted('restored')).toEqual([[restored, true]])
})

it('the editor opened after a restore that the schedule lacks says it, and saving includes the text', async () => {
  const { flights, schedule } = scheduledElsewhere()
  const restored = { ...postFixture(documentFixture('Restored version'), '2'), schedule: { ...schedule } }
  const { wrapper } = await mountEditor(markRaw(restored), undefined, [], { scheduleUnseen: true })
  expect(missed(wrapper)).toBe(true)
  await clickSave(wrapper)
  expect(known(flights)).toEqual(['1'])
  expect(schedule.savedRevision).toBe('2')
  expect(missed(wrapper)).toBe(false)
})

it('opening a post with text saved after it was scheduled says it, and Save draft includes the text', async () => {
  const saved = postFixture(documentFixture('Saved automatically'), '2'), { flights, schedule } = scheduledElsewhere(saved)
  schedule.savedRevision = '1'
  const { wrapper } = await mountEditor(markRaw({ ...saved, schedule: { ...schedule } }))
  expect(missed(wrapper)).toBe(true)
  await clickSave(wrapper)
  expect(known(flights)).toEqual(['1'])
  expect(schedule.savedRevision).toBe('2')
  expect(missed(wrapper)).toBe(false)
})

it.each(['cancelled', 'admitted', 'blocked'] as const)('opening a post whose %s schedule has older text says nothing', async state => {
  const { schedule } = scheduledElsewhere()
  const { wrapper } = await mountEditor(markRaw({ ...postFixture(documentFixture('Saved automatically'), '2'), schedule: { ...schedule, state } }))
  expect(missed(wrapper)).toBe(false)
})

it('a schedule of the text on screen says nothing, but the next save does not move it unsaid', async () => {
  const { flights, schedule } = scheduledElsewhere()
  const { wrapper, owner } = await mountEditor(markRaw(postFixture()))
  owner.updateStatus({ ...postFixture(), schedule: { ...schedule } }); await flushPromises()
  expect(missed(wrapper)).toBe(false)
  owner.editMetadata({ summary: 'Unfinished' })
  await clickSave(wrapper)
  expect(known(flights)).toEqual([undefined])
  expect(missed(wrapper)).toBe(true)
  await clickSave(wrapper)
  expect(known(flights)).toEqual([undefined, '1'])
  expect(missed(wrapper)).toBe(false)
})

it('keeping my text after a conflict does not move the schedule the conflict brought', async () => {
  vi.stubGlobal('confirm', vi.fn(() => true))
  const { flights, schedule, latest } = scheduledElsewhere(postFixture(documentFixture('Theirs'), '2'))
  const save = hoisted.transport
  hoisted.transport = async () => { hoisted.transport = save; throw new HttpError('Draft changed', 409, 'conflict') }
  const { wrapper, owner } = await mountEditor(markRaw(postFixture()))
  owner.editMetadata({ summary: 'Mine' })
  await clickSave(wrapper)
  expect(owner.conflict.value).toBe(true)
  api.getPostDocument.mockResolvedValueOnce({ ...latest(), schedule: { ...schedule } })
  wrapper.findComponent({ name: 'ManagedEditorNotice' }).vm.$emit('keep'); await flushPromises()
  expect(kinds(flights)).toEqual(['explicit'])
  expect(known(flights)).toEqual([undefined])
  expect(schedule.savedRevision).toBe('2')
  expect(missed(wrapper)).toBe(true)
})

it('a restore that keeps the local text shows its own message and the notice', async () => {
  vi.stubGlobal('confirm', vi.fn(() => true))
  const { schedule } = scheduledElsewhere()
  api.restorePostVersion.mockResolvedValueOnce({ ...postFixture(documentFixture('Restored version'), '2'), schedule: { ...schedule } } as PostDocumentState)
  const { wrapper } = await mountEditor(markRaw(postFixture()))
  await wrapper.findAll('.editor-status button').find(button => button.text() === 'Versions')!.trigger('click')
  editorStub.composing = true
  wrapper.findComponent({ name: 'ManagedVersionsDialog' }).vm.$emit('restore', { publishedVersion: 4 }); await flushPromises()
  expect(wrapper.emitted('restored')).toBeUndefined()
  expect(notice(wrapper)).toBe('Version restored. Later local changes were kept; reopen the article to review them.')
  expect(missed(wrapper)).toBe(true)
})

/** The page after an automatic save brought a schedule of older text. */
async function missedOnScreen() {
  const elsewhere = scheduledElsewhere()
  const { wrapper, owner } = await mountEditor(markRaw(postFixture()))
  vi.useFakeTimers()
  owner.editMetadata({ summary: 'Unfinished' })
  await waitForAutomaticSave()
  expect(missed(wrapper)).toBe(true)
  return { ...elsewhere, wrapper, owner }
}

it('the notice goes when another tab cancelled the schedule', async () => {
  const { wrapper, owner, schedule } = await missedOnScreen()
  schedule.state = 'cancelled'
  owner.editMetadata({ summary: 'More' })
  await waitForAutomaticSave()
  expect(missed(wrapper)).toBe(false)
})

it('the notice stays when cancelling the schedule fails', async () => {
  const { wrapper } = await missedOnScreen()
  vi.stubGlobal('fetch', vi.fn(async () => { throw new TypeError('Failed to fetch') }))
  await wrapper.find('button[aria-label="Article settings"]').trigger('click')
  wrapper.findComponent({ name: 'ManagedArticleSettings' }).vm.$emit('cancel-schedule'); await flushPromises()
  expect(notice(wrapper)).toContain('Failed to fetch')
  expect(missed(wrapper)).toBe(true)
})

it('the notice does not cover that the deletion is queued', async () => {
  vi.stubGlobal('confirm', vi.fn(() => true))
  const { wrapper } = await missedOnScreen()
  api.deletePostDocument.mockResolvedValueOnce({ id: 'operation', status: 'queued', revision: 2, details: null })
  await wrapper.find('button[aria-label="Article settings"]').trigger('click')
  wrapper.findComponent({ name: 'ManagedArticleSettings' }).vm.$emit('delete'); await flushPromises()
  expect(notice(wrapper)).toBe('Deletion queued')
  expect(missed(wrapper)).toBe(true)
})

it('Discard changes brings a schedule from another tab as one the author has not seen', async () => {
  const { schedule } = scheduledElsewhere()
  const live = { ...postFixture(documentFixture('Live'), '3'), schedule: { ...schedule, savedRevision: '3' } }
  vi.mocked(discardPostDraft).mockResolvedValueOnce(live)
  const { wrapper } = await mountEditor(markRaw(postFixture()))
  wrapper.findComponent({ name: 'PostPageHeader' }).vm.$emit('discardChanges'); await flushPromises()
  expect(wrapper.emitted('restored')).toEqual([[live, true]])
})

it('the schedule dialog replaces the schedule on screen when it opened, not one an automatic save brought since', async () => {
  const { wrapper, latest, answer } = await savingAutomatically()
  const sent: Record<string, unknown>[] = []
  vi.stubGlobal('fetch', vi.fn(async (_url: string, init?: RequestInit) => {
    sent.push(JSON.parse(String(init?.body)))
    return new Response(JSON.stringify({ code: 'conflict', error: 'The schedule was changed in the meantime.' }), { status: 409 })
  }))
  await wrapper.find('button[aria-label="Article settings"]').trigger('click')
  wrapper.findComponent({ name: 'ManagedArticleSettings' }).vm.$emit('schedule'); await flushPromises()
  await answer()
  server.post = latest()
  await wrapper.get('input[type="datetime-local"]').setValue('2099-01-01T10:00')
  await wrapper.findAll('.modal-actions button').find(item => item.text() === 'Schedule')!.trigger('click'); await flushPromises()
  expect(sent.map(body => body.expectedScheduleVersion)).toEqual([null])
  expect(notice(wrapper)).toContain('The schedule was changed in the meantime.')
})

it('a newer draft that replaces the page brings a schedule the author has not seen', async () => {
  const { schedule } = scheduledElsewhere()
  const newer = { ...postFixture(documentFixture('Theirs'), '3'), schedule: { ...schedule, savedRevision: '2' } }
  api.getPostDocument.mockResolvedValueOnce(newer)
  const { wrapper } = await mountEditor(markRaw(postFixture()))
  await wrapper.get('.document-actions button.primary').trigger('click'); await flushPromises()
  await wrapper.findComponent({ name: 'PublishDialog' }).findAll('.modal-actions button').find(item => item.text() === 'Publish')!.trigger('click'); await flushPromises()
  expect(wrapper.emitted('restored')).toEqual([[newer, true]])
})

it('Discard changes during an automatic save does not move the schedule its answer brings', async () => {
  const { wrapper, owner, flights, schedule, answer } = await savingAutomatically()
  vi.mocked(discardPostDraft).mockRejectedValueOnce(new HttpError('Unavailable', 503, 'unavailable'))
  owner.editMetadata({ summary: 'To be discarded' })
  wrapper.findComponent({ name: 'PostPageHeader' }).vm.$emit('discardChanges'); await flushPromises()
  await answer()
  expect(kinds(flights)).toEqual(['automatic', 'explicit'])
  expect(known(flights)).toEqual([undefined, undefined])
  expect(schedule.savedRevision).toBe('1')
})
