/** ManagedPostEditor: saving a post that another tab scheduled in the meantime. */
import { expect, it, vi } from 'vitest'
import { flushPromises, type VueWrapper } from '@vue/test-utils'
import { markRaw } from 'vue'
import type { SaveFlight } from '../../editor/visual/save-flight'
import { documentFixture, postFixture } from '../../composables/visual-post/test-fixtures'
import { api, clickSave, hoisted, mountEditor, notice, waitForAutomaticSave } from './ManagedPostEditor.test-support'
// Loaded here, where the mocks below apply, before the helpers mount it.
import './ManagedPostEditor.vue'
vi.mock('../../composables/useAuth', async () => (await import('./ManagedPostEditor.test-support')).mocks.auth)
vi.mock('../../composables/useVisualPostDocument', async importOriginal => (await import('./ManagedPostEditor.test-support')).mocks.visualDocument(await importOriginal()))
vi.mock('../../api/post-documents', async importOriginal => ({ ...await importOriginal<typeof import('../../api/post-documents')>(), ...(await import('./ManagedPostEditor.test-support')).api }))
vi.mock('../../composables/visual-post/preview', async () => (await import('./ManagedPostEditor.test-support')).mocks.preview)
vi.mock('../../composables/visual-post/refresh', async () => (await import('./ManagedPostEditor.test-support')).mocks.refresh)
vi.mock('../../api/client', async importOriginal => (await import('./ManagedPostEditor.test-support')).mocks.client(await importOriginal()))

const MISSED = 'This post has been scheduled in the meantime, without your last changes. Save again to include them.'

/**
 * The server after another tab scheduled revision 1 of the post this tab has open as a draft. An explicit save moves
 * the schedule only when it names it, and text the server already holds gets no new revision.
 */
function scheduledElsewhere() {
  const flights: SaveFlight[] = []
  let saved = postFixture()
  const schedule = { version: '1', savedRevision: '1', state: 'waiting' as const, dueAt: '2030-01-01T00:00:00Z', operationId: null }
  hoisted.transport = async flight => {
    flights.push(flight)
    const changed = JSON.stringify(flight.requested.document) !== JSON.stringify(saved.document)
    const draftRevision = changed ? String(Number(saved.draftRevision) + 1) : saved.draftRevision
    if (flight.mode?.kind === 'explicit' && flight.mode.expectedScheduleVersion === schedule.version) schedule.savedRevision = draftRevision
    saved = { ...postFixture(flight.requested.document, draftRevision), schedule: { ...schedule } }
    return saved
  }
  return { flights, schedule, latest: () => saved }
}
const known = (flights: SaveFlight[]) => flights.map(flight => flight.mode?.expectedScheduleVersion)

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
  expect(notice(wrapper)).toBe(MISSED)
  await clickSave(wrapper)
  expect(known(flights)).toEqual([undefined, '1'])
  expect(schedule.savedRevision).toBe('2')
  expect(owner.saved.value?.schedule?.savedRevision).toBe(owner.saved.value?.draftRevision)
  expect(notice(wrapper)).toBe('')
})

it('an address change that saves first says it, and saving again includes the text', async () => {
  const { flights, schedule, latest } = scheduledElsewhere()
  api.movePostDocument.mockImplementation(async (_postId, _revision, category, slug) => ({ ...latest(), location: { space: 'blog', category, slug } }))
  const { wrapper, owner } = await mountEditor(markRaw(postFixture()))
  owner.editMetadata({ summary: 'Unfinished' })
  await changeAddress(wrapper)
  expect(owner.saved.value?.location.slug).toBe('night-market')
  expect(notice(wrapper)).toBe(MISSED)
  await clickSave(wrapper)
  expect(known(flights)).toEqual([undefined, '1'])
  expect(schedule.savedRevision).toBe('2')
  expect(notice(wrapper)).toBe('')
})

it('an address change whose save includes the text takes the earlier notice away', async () => {
  const { schedule, latest } = scheduledElsewhere()
  api.movePostDocument.mockImplementation(async (_postId, _revision, category, slug) => ({ ...latest(), location: { space: 'blog', category, slug } }))
  const { wrapper, owner } = await mountEditor(markRaw(postFixture()))
  owner.editMetadata({ summary: 'Unfinished' })
  await clickSave(wrapper)
  expect(notice(wrapper)).toBe(MISSED)
  owner.editMetadata({ summary: 'Finished' })
  await changeAddress(wrapper)
  expect(schedule.savedRevision).toBe('3')
  expect(notice(wrapper)).toBe('')
})

it('an automatic save says nothing', async () => {
  const { flights } = scheduledElsewhere()
  const { wrapper, owner } = await mountEditor(markRaw(postFixture()))
  vi.useFakeTimers()
  owner.editMetadata({ summary: 'Unfinished' })
  await waitForAutomaticSave()
  expect(flights.map(flight => flight.mode?.kind)).toEqual(['automatic'])
  expect(notice(wrapper)).toBe('')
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
  expect(notice(wrapper)).toBe(MISSED)
})

it('cancelling the schedule takes the notice away', async () => {
  const { schedule } = scheduledElsewhere()
  const { wrapper, owner } = await mountEditor(markRaw(postFixture()))
  owner.editMetadata({ summary: 'Unfinished' })
  await clickSave(wrapper)
  expect(notice(wrapper)).toBe(MISSED)
  vi.stubGlobal('fetch', vi.fn(async () => new Response(JSON.stringify({ ...schedule, version: '2', state: 'cancelled' }))))
  await wrapper.find('button[aria-label="Article settings"]').trigger('click')
  wrapper.findComponent({ name: 'ManagedArticleSettings' }).vm.$emit('cancel-schedule')
  await flushPromises()
  expect(notice(wrapper)).toBe('Schedule cancelled')
})

it.each([['without', '1', true], ['with', '2', false]] as const)('a restore whose answer has a schedule %s the restored text tells the page', async (_, savedRevision, missed) => {
  vi.stubGlobal('confirm', vi.fn(() => true))
  const { schedule } = scheduledElsewhere()
  const restored = { ...postFixture(documentFixture('Restored version'), '2'), schedule: { ...schedule, savedRevision } }
  api.restorePostVersion.mockResolvedValueOnce(restored)
  const { wrapper } = await mountEditor(markRaw(postFixture()))
  await wrapper.findAll('.editor-status button').find(button => button.text() === 'Versions')!.trigger('click')
  wrapper.findComponent({ name: 'ManagedVersionsDialog' }).vm.$emit('restore', { publishedVersion: 4 }); await flushPromises()
  expect(wrapper.emitted('restored')).toEqual([[restored, missed]])
})

it('the editor opened after such a restore says it, and saving includes the text', async () => {
  const { flights, schedule } = scheduledElsewhere()
  const restored = { ...postFixture(documentFixture('Restored version'), '2'), schedule: { ...schedule } }
  const { wrapper } = await mountEditor(markRaw(restored), undefined, [], { scheduledMeanwhile: true })
  expect(notice(wrapper)).toBe(MISSED)
  await clickSave(wrapper)
  expect(known(flights)).toEqual(['1'])
  expect(schedule.savedRevision).toBe('2')
  expect(notice(wrapper)).toBe('')
})

it('opening a post with text saved after it was scheduled says nothing', async () => {
  const { schedule } = scheduledElsewhere()
  const { wrapper } = await mountEditor(markRaw({ ...postFixture(documentFixture('Saved automatically'), '2'), schedule: { ...schedule } }))
  expect(notice(wrapper)).toBe('')
})
