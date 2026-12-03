/**
 * ManagedPostEditor and Article settings: the post's address changes only when the author edits it, a published post
 * asks before it moves, and the settings show the host's version counts and open its Unpublish confirmation.
 */
import { expect, it, vi } from 'vitest'
import { flushPromises, type VueWrapper } from '@vue/test-utils'
import { markRaw } from 'vue'
import type { PostDocumentState, SaveFlight } from '../../editor/visual/save-flight'
import { documentFixture, ids, postFixture } from '../../composables/visual-post/test-fixtures'
import { getPostVersions, movePostDocument } from '../../api/post-documents'
import { HttpError } from '../../api/http-error'
import { clickSave, hoisted, mountEditor, notice } from './ManagedPostEditor.test-support'
// Loaded here, where the mocks below apply, before the helpers mount it.
import './ManagedPostEditor.vue'
const media = vi.hoisted(() => ({ namePrefix: undefined as undefined | (() => string) }))
vi.mock('../../composables/useAuth', async () => (await import('./ManagedPostEditor.test-support')).mocks.auth)
vi.mock('../../composables/useVisualPostDocument', async importOriginal => (await import('./ManagedPostEditor.test-support')).mocks.visualDocument(await importOriginal()))
vi.mock('../../api/post-documents', async importOriginal => ({ ...await importOriginal<typeof import('../../api/post-documents')>(), ...(await import('./ManagedPostEditor.test-support')).api }))
vi.mock('../../composables/visual-post/preview', async () => (await import('./ManagedPostEditor.test-support')).mocks.preview)
vi.mock('../../composables/visual-post/refresh', async () => (await import('./ManagedPostEditor.test-support')).mocks.refresh)
// Article settings lists the space's posts for its parent picker.
vi.mock('../../api/client', async importOriginal => ({ ...(await import('./ManagedPostEditor.test-support')).mocks.client(await importOriginal()), listPostsLight: vi.fn(async () => []) }))
vi.mock('../../composables/visual-post/media-operations', () => ({ createPostMediaOperations: (options: { namePrefix: () => string }) => { media.namePrefix = options.namePrefix; return {} } }))

const real = ['ManagedArticleSettings']
const addressInUse = () => new HttpError('Address in use', 409, 'address_in_use')
/** Saves record their flight and answer at `slug`, or at the slug the flight asked for. */
function recordSaves(slug?: string) {
  const flights: SaveFlight[] = []
  hoisted.transport = async flight => { flights.push(flight); return { ...postFixture(flight.requested.document), location: { space: 'blog', category: 'journal', slug: slug ?? flight.creation?.slug ?? 'night-market' } } }
  return flights
}
function publishedState(state: 'published' | 'scheduled' = 'published'): PostDocumentState {
  return { ...postFixture(documentFixture('Draft text')), publishedRevision: '1', liveVersion: 3,
    status: { state, draftDiffers: false, liveChanged: false, scheduledFor: state === 'scheduled' ? '2026-12-01T09:00:00Z' : null, invalidPublishAt: null, draftSavedAt: 100, live: { version: 3, publishedAt: 100, publishedBy: null } } }
}
const settings = (wrapper: VueWrapper) => wrapper.findComponent({ name: 'ManagedArticleSettings' })
const addressField = (wrapper: VueWrapper) => settings(wrapper).get('input')
async function openSettings(wrapper: VueWrapper) { await wrapper.find('button[aria-label="Article settings"]').trigger('click'); await flushPromises() }
async function done(wrapper: VueWrapper) { await settings(wrapper).get('form').trigger('submit'); await flushPromises() }
const changeAddress = (wrapper: VueWrapper) => wrapper.findAll('.stub-dialog').find(dialog => dialog.find('h2').text() === 'Change address?')
const actionButton = (dialog: ReturnType<typeof changeAddress>, name: string) => dialog!.findAll('.modal-actions button').find(button => button.text() === name)!

it('a first save without an edited address sends no slug', async () => {
  const flights = recordSaves()
  const { wrapper, owner } = await mountEditor()
  owner.editMetadata({ title: 'Night market' })
  await clickSave(wrapper)
  expect(flights[0]!.creation).toEqual({ category: 'journal' })
})

it('Done without editing the address on a post never saved still sends no slug', async () => {
  const flights = recordSaves()
  const { wrapper, owner } = await mountEditor(undefined, undefined, real)
  owner.editMetadata({ title: 'Night market' })
  await openSettings(wrapper)
  expect((addressField(wrapper).element as HTMLInputElement).value).toBe('night-market')
  await done(wrapper)
  expect(settings(wrapper).exists()).toBe(false)
  await clickSave(wrapper)
  expect(flights).toHaveLength(1)
  expect(flights[0]!.creation).toEqual({ category: 'journal' })
})

it('editing the address of a post never saved sends that slug', async () => {
  const flights = recordSaves()
  const { wrapper, owner } = await mountEditor(undefined, undefined, real)
  owner.editMetadata({ title: 'Night market' })
  await openSettings(wrapper)
  await addressField(wrapper).setValue(' stalls ')
  await done(wrapper)
  expect(movePostDocument).not.toHaveBeenCalled()
  await clickSave(wrapper)
  expect(flights[0]!.creation).toEqual({ category: 'journal', slug: 'stalls' })
})

it('editing the address of a file post never saved saves at the file address, then moves', async () => {
  const file = markRaw({ location: { space: 'blog', category: 'journal', slug: 'story' }, document: postFixture().document, sourceHash: 'captured' })
  const flights: SaveFlight[] = []
  hoisted.transport = async flight => { flights.push(flight); expect(movePostDocument).not.toHaveBeenCalled(); return { ...postFixture(file.document), location: file.location } }
  const { wrapper, owner } = await mountEditor(undefined, file, real)
  await openSettings(wrapper)
  expect((addressField(wrapper).element as HTMLInputElement).value).toBe('story')
  await addressField(wrapper).setValue('new-story')
  await done(wrapper)
  expect(flights.map(flight => flight.creation)).toEqual([{ category: 'journal', slug: 'story', file: { sourceHash: 'captured' } }])
  expect(movePostDocument).toHaveBeenCalledExactlyOnceWith(ids.post, '1', 'journal', 'new-story')
  expect(owner.saved.value?.location).toEqual({ space: 'blog', category: 'journal', slug: 'new-story' })
  expect(settings(wrapper).exists()).toBe(false)
})

it('Done without editing the address never moves the post', async () => {
  // The address follows the title: a save while Article settings is open gives the post a new address.
  recordSaves('night-market')
  const { wrapper, owner } = await mountEditor(markRaw({ ...postFixture(), addressFollowsTitle: true }), undefined, real)
  await openSettings(wrapper)
  expect((addressField(wrapper).element as HTMLInputElement).value).toBe('a-story')
  owner.editMetadata({ title: 'Night market' })
  await clickSave(wrapper)
  expect(owner.saved.value?.location.slug).toBe('night-market')
  await done(wrapper)
  expect(movePostDocument).not.toHaveBeenCalled()
  expect(settings(wrapper).exists()).toBe(false)
  expect(owner.saved.value?.location.slug).toBe('night-market')
})

it('editing the address of a saved post that was never published moves it at once', async () => {
  recordSaves()
  const { wrapper, owner } = await mountEditor(markRaw(postFixture()), undefined, real)
  await openSettings(wrapper)
  await addressField(wrapper).setValue('night-market')
  await done(wrapper)
  expect(changeAddress(wrapper)).toBeUndefined()
  expect(movePostDocument).toHaveBeenCalledExactlyOnceWith(ids.post, '1', 'journal', 'night-market')
  expect(owner.saved.value?.location.slug).toBe('night-market')
  expect(settings(wrapper).exists()).toBe(false)
})

it.each(['published', 'scheduled'] as const)('changing the address of a %s post asks first', async state => {
  recordSaves()
  const { wrapper, owner } = await mountEditor(markRaw(publishedState(state)), undefined, real)
  await openSettings(wrapper)
  await addressField(wrapper).setValue('night-market-east')
  await settings(wrapper).findAll('input')[1]!.setValue('market, night')
  await done(wrapper)
  expect(movePostDocument).not.toHaveBeenCalled()
  const dialog = changeAddress(wrapper)!
  expect(dialog.find('.close-button').attributes('aria-label')).toBe('Close change address')
  expect(dialog.findAll('dl > div').map(line => [line.get('dt').text(), line.get('dd').text()])).toEqual([['Current address', '/journal/a-story'], ['New address', '/journal/night-market-east']])
  expect(dialog.findAll('.modal-actions button').map(button => button.text())).toEqual(['Cancel', 'Move post'])
  expect(settings(wrapper).exists()).toBe(true)
  await actionButton(dialog, 'Move post').trigger('click'); await flushPromises()
  expect(movePostDocument).toHaveBeenCalledExactlyOnceWith(ids.post, '1', 'journal', 'night-market-east')
  expect(owner.snapshot.value.document.metadata.tags).toEqual(['market', 'night'])
  expect(owner.saved.value?.location.slug).toBe('night-market-east')
  expect(changeAddress(wrapper)).toBeUndefined()
  expect(settings(wrapper).exists()).toBe(false)
})

it('Cancel in Change address? keeps Article settings open with what was typed', async () => {
  recordSaves()
  const { wrapper, owner } = await mountEditor(markRaw(publishedState()), undefined, real)
  await openSettings(wrapper)
  await addressField(wrapper).setValue('night-market-east')
  await settings(wrapper).findAll('input')[1]!.setValue('market')
  await done(wrapper)
  await actionButton(changeAddress(wrapper), 'Cancel').trigger('click'); await flushPromises()
  expect(changeAddress(wrapper)).toBeUndefined()
  expect((addressField(wrapper).element as HTMLInputElement).value).toBe('night-market-east')
  expect(owner.snapshot.value.document.metadata.tags).toEqual([])
  await done(wrapper)
  await changeAddress(wrapper)!.get('.close-button').trigger('click'); await flushPromises()
  expect(changeAddress(wrapper)).toBeUndefined()
  expect(settings(wrapper).exists()).toBe(true)
  expect(movePostDocument).not.toHaveBeenCalled()
  expect(owner.saved.value?.location.slug).toBe('a-story')
})

it('a taken typed address shows Address in use under the field', async () => {
  recordSaves()
  vi.mocked(movePostDocument).mockRejectedValueOnce(addressInUse())
  const { wrapper, owner } = await mountEditor(markRaw(postFixture()), undefined, real)
  await openSettings(wrapper)
  await addressField(wrapper).setValue('taken')
  await done(wrapper)
  expect(settings(wrapper).exists()).toBe(true)
  const field = addressField(wrapper), message = settings(wrapper).get('.field-error')
  expect(message.text()).toBe('Address in use')
  expect(field.attributes('aria-invalid')).toBe('true')
  expect(field.attributes('aria-describedby')).toBe(message.attributes('id'))
  expect(notice(wrapper)).toBe('')
  expect(owner.saved.value?.location.slug).toBe('a-story')
  await field.setValue('taken-2')
  expect(settings(wrapper).find('.field-error').exists()).toBe(false)
  expect(addressField(wrapper).attributes('aria-invalid')).toBeUndefined()
  expect(addressField(wrapper).attributes('aria-describedby')).toBeUndefined()
})

it('a taken address from Move post closes Change address? and shows Address in use under the field', async () => {
  recordSaves()
  vi.mocked(movePostDocument).mockRejectedValueOnce(addressInUse())
  const { wrapper } = await mountEditor(markRaw(publishedState()), undefined, real)
  await openSettings(wrapper)
  await addressField(wrapper).setValue('taken')
  await done(wrapper)
  await actionButton(changeAddress(wrapper), 'Move post').trigger('click'); await flushPromises()
  expect(changeAddress(wrapper)).toBeUndefined()
  expect(settings(wrapper).get('.field-error').text()).toBe('Address in use')
  // Changing the category clears it too.
  await wrapper.setProps({ categories: [{ slug: 'journal', name: 'Journal' }, { slug: 'notes', name: 'Notes' }] })
  await settings(wrapper).get('select').setValue('notes')
  expect(settings(wrapper).find('.field-error').exists()).toBe(false)
})

it('a save refused because the address is in use says where to change it', async () => {
  hoisted.transport = async () => { throw addressInUse() }
  const { wrapper, owner } = await mountEditor()
  owner.editMetadata({ title: 'Night market' })
  await clickSave(wrapper)
  expect(notice(wrapper)).toBe('This address is already in use. Change it in Article settings.')
})

it('shows the address with the category in front of it', async () => {
  recordSaves()
  const { wrapper } = await mountEditor(markRaw(postFixture()), undefined, real)
  await wrapper.setProps({ categories: [{ slug: 'journal', name: 'Journal' }, { slug: 'notes', name: 'Notes' }] })
  await openSettings(wrapper)
  const label = settings(wrapper).get('label')
  expect(label.text()).toBe('Address/journal/')
  await settings(wrapper).get('select').setValue('notes')
  expect(settings(wrapper).get('label').text()).toBe('Address/notes/')
})

it('names pasted pictures after the saved address', async () => {
  recordSaves()
  const { owner } = await mountEditor(markRaw({ ...postFixture(), addressFollowsTitle: true }))
  owner.editMetadata({ title: 'Night market' })
  expect(media.namePrefix!()).toBe('a-story')
})

it('a refused save before a move shows the page notice and no field error', async () => {
  const file = markRaw({ location: { space: 'blog', category: 'journal', slug: 'story' }, document: postFixture().document, sourceHash: 'captured' })
  hoisted.transport = async () => { throw addressInUse() }
  const { wrapper } = await mountEditor(undefined, file, real)
  await openSettings(wrapper)
  await addressField(wrapper).setValue('new-story')
  await done(wrapper)
  expect(movePostDocument).not.toHaveBeenCalled()
  expect(settings(wrapper).exists()).toBe(true)
  expect(settings(wrapper).find('.field-error').exists()).toBe(false)
  expect(addressField(wrapper).attributes('aria-invalid')).toBeUndefined()
  expect(notice(wrapper)).toBe('This address is already in use. Change it in Article settings.')
})

it('a post never saved can leave the address empty, and its first save still sends no slug', async () => {
  const flights = recordSaves()
  const { wrapper, owner } = await mountEditor(undefined, undefined, real)
  owner.editMetadata({ title: '東京の夜市' })
  await openSettings(wrapper)
  expect((addressField(wrapper).element as HTMLInputElement).value).toBe('')
  expect(addressField(wrapper).attributes('required')).toBeUndefined()
  await settings(wrapper).findAll('input')[1]!.setValue('night')
  await done(wrapper)
  expect(settings(wrapper).exists()).toBe(false)
  expect(owner.snapshot.value.document.metadata.tags).toEqual(['night'])
  await clickSave(wrapper)
  expect(flights[0]!.creation).toEqual({ category: 'journal' })
})

it('a saved post needs an address', async () => {
  recordSaves()
  const { wrapper } = await mountEditor(markRaw(postFixture()), undefined, real)
  await openSettings(wrapper)
  expect(addressField(wrapper).attributes('required')).toBeDefined()
})

it('a blank address on a saved post counts as not edited', async () => {
  recordSaves()
  const { wrapper, owner } = await mountEditor(markRaw(postFixture()), undefined, real)
  await openSettings(wrapper)
  await addressField(wrapper).setValue('   ')
  await done(wrapper)
  expect(movePostDocument).not.toHaveBeenCalled()
  expect(settings(wrapper).exists()).toBe(false)
  expect(owner.saved.value?.location.slug).toBe('a-story')
})

it('a failed Move post leaves the other settings unapplied, and Cancel keeps them so', async () => {
  recordSaves()
  vi.mocked(movePostDocument).mockRejectedValueOnce(addressInUse())
  const { wrapper, owner } = await mountEditor(markRaw(publishedState()), undefined, real)
  await openSettings(wrapper)
  await addressField(wrapper).setValue('taken')
  await settings(wrapper).findAll('input')[1]!.setValue('market')
  await done(wrapper)
  await actionButton(changeAddress(wrapper), 'Move post').trigger('click'); await flushPromises()
  expect(settings(wrapper).get('.field-error').text()).toBe('Address in use')
  expect(owner.snapshot.value.document.metadata.tags).toEqual([])
  await settings(wrapper).findAll('.modal-actions button').find(button => button.text() === 'Cancel')!.trigger('click'); await flushPromises()
  expect(settings(wrapper).exists()).toBe(false)
  expect(owner.snapshot.value.document.metadata.tags).toEqual([])
})

it('a failed immediate move leaves the other settings unapplied', async () => {
  recordSaves()
  vi.mocked(movePostDocument).mockRejectedValueOnce(new Error('offline'))
  const { wrapper, owner } = await mountEditor(markRaw(postFixture()), undefined, real)
  await openSettings(wrapper)
  await addressField(wrapper).setValue('night-market')
  await settings(wrapper).findAll('input')[1]!.setValue('market')
  await done(wrapper)
  expect(settings(wrapper).exists()).toBe(true)
  expect(notice(wrapper)).toBe('offline')
  expect(owner.snapshot.value.document.metadata.tags).toEqual([])
})

it('a scheduled post with no live version moves at once', async () => {
  recordSaves()
  const scheduled = { ...publishedState('scheduled'), publishedRevision: null, liveVersion: null }
  scheduled.status = { ...scheduled.status, live: null }
  const { wrapper } = await mountEditor(markRaw(scheduled), undefined, real)
  await openSettings(wrapper)
  await addressField(wrapper).setValue('night-market')
  await done(wrapper)
  expect(changeAddress(wrapper)).toBeUndefined()
  expect(movePostDocument).toHaveBeenCalledExactlyOnceWith(ids.post, '1', 'journal', 'night-market')
})

it('a published post opened from its file asks first, saves at the file address, then moves', async () => {
  const live = publishedState()
  const file = markRaw({ location: { space: 'blog', category: 'journal', slug: 'story' }, document: postFixture().document, sourceHash: 'captured', status: live.status })
  const flights: SaveFlight[] = []
  hoisted.transport = async flight => { flights.push(flight); expect(movePostDocument).not.toHaveBeenCalled(); return { ...live, document: file.document, location: file.location } }
  const { wrapper, owner } = await mountEditor(undefined, file, real)
  await openSettings(wrapper)
  await addressField(wrapper).setValue('new-story')
  await done(wrapper)
  expect(flights).toEqual([])
  const dialog = changeAddress(wrapper)!
  expect(dialog.findAll('dl > div').map(line => line.get('dd').text())).toEqual(['/journal/story', '/journal/new-story'])
  await actionButton(dialog, 'Move post').trigger('click'); await flushPromises()
  expect(flights.map(flight => flight.creation)).toEqual([{ category: 'journal', slug: 'story', file: { sourceHash: 'captured' } }])
  expect(movePostDocument).toHaveBeenCalledExactlyOnceWith(ids.post, '1', 'journal', 'new-story')
  expect(owner.saved.value?.location.slug).toBe('new-story')
  expect(settings(wrapper).exists()).toBe(false)
})

it('after taking a version moved to another category, editing only the slug moves within that category', async () => {
  recordSaves()
  const { wrapper, owner } = await mountEditor(markRaw(postFixture()), undefined, real)
  expect(await owner.resolveConflict({ ...postFixture(), location: { space: 'blog', category: 'notes', slug: 'x' } })).toBe(true)
  await openSettings(wrapper)
  expect(settings(wrapper).text()).toContain('/notes/')
  await addressField(wrapper).setValue('y')
  await done(wrapper)
  expect(movePostDocument).toHaveBeenCalledExactlyOnceWith(ids.post, '1', 'notes', 'y')
})

it("Article settings shows the post's published total and draft count", async () => {
  vi.mocked(getPostVersions).mockResolvedValue({ published: [], drafts: [1, 2].map(slot => ({ slot, revision: String(slot), savedAt: 100, savedBy: null, current: slot === 2, kept: false })), publishedTotal: 7 })
  const { wrapper } = await mountEditor(markRaw(postFixture()), undefined, real)
  await openSettings(wrapper)
  expect(getPostVersions).toHaveBeenCalledExactlyOnceWith(ids.post)
  expect(settings(wrapper).props('versionCounts')).toEqual({ published: 7, drafts: 2 })
})

it('Article settings keeps Open without counts when the versions cannot be loaded', async () => {
  vi.mocked(getPostVersions).mockRejectedValue(new Error('offline'))
  const { wrapper } = await mountEditor(markRaw(postFixture()), undefined, real)
  await openSettings(wrapper)
  expect(settings(wrapper).props('versionCounts')).toBeNull()
  const row = settings(wrapper).findAll('[role="group"]').find(group => group.text().startsWith('Versions'))!
  expect(row.find('.row-value').text()).toBe('')
  expect(row.get('button').text()).toBe('Open')
})

it('Unpublish in Article settings opens the Unpublish confirmation', async () => {
  const { wrapper } = await mountEditor(markRaw(publishedState()), undefined, real)
  await openSettings(wrapper)
  await settings(wrapper).findAll('button').find(button => button.text() === 'Unpublish')!.trigger('click'); await flushPromises()
  expect(settings(wrapper).exists()).toBe(false)
  expect(wrapper.findComponent({ name: 'ConfirmModal' }).exists()).toBe(true)
})
