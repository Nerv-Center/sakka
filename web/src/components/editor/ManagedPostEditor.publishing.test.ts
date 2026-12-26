/** ManagedPostEditor: publishing with a version note, unpublishing, and a live copy changed outside the editor. */
import { describe, expect, it, vi } from 'vitest'
import { flushPromises, type VueWrapper } from '@vue/test-utils'
import { markRaw } from 'vue'
import type { PostDocumentState } from '../../editor/visual/save-flight'
import { documentFixture, ids, postFixture } from '../../composables/visual-post/test-fixtures'
import { discardPostDraft, getLiveComparison, getPostDocument, publishPostDocument, unpublishPostDocument } from '../../api/post-documents'
import { HttpError } from '../../api/http-error'
import { useLocale } from '../../composables/useLocale'
import { localTimeValue } from '../../utils/publication-date'
import { formatDateTime } from '../../utils/time-format'
import { answers, api, hoisted, mountEditor, notice, waitForAutomaticSave } from './ManagedPostEditor.test-support'
// Loaded here, where the mocks below apply, before the helpers mount it.
import './ManagedPostEditor.vue'
vi.mock('../../composables/useAuth', async () => (await import('./ManagedPostEditor.test-support')).mocks.auth)
vi.mock('../../composables/useVisualPostDocument', async importOriginal => (await import('./ManagedPostEditor.test-support')).mocks.visualDocument(await importOriginal()))
vi.mock('../../api/post-documents', async importOriginal => ({ ...await importOriginal<typeof import('../../api/post-documents')>(), ...(await import('./ManagedPostEditor.test-support')).api }))
vi.mock('../../composables/visual-post/preview', async () => (await import('./ManagedPostEditor.test-support')).mocks.preview)
vi.mock('../../composables/visual-post/refresh', async () => (await import('./ManagedPostEditor.test-support')).mocks.refresh)
vi.mock('../../api/client', async importOriginal => (await import('./ManagedPostEditor.test-support')).mocks.client(await importOriginal()))

/** A published post at live version 3 whose saved draft differs from it, or whose live copy changed outside the editor. */
function publishedState(overrides: Partial<PostDocumentState['status']> = {}): PostDocumentState {
  return { ...postFixture(documentFixture('Draft text')), publishedRevision: '1', liveVersion: 3,
    status: { state: 'published', draftDiffers: true, liveChanged: false, scheduledFor: null, invalidPublishAt: null, draftSavedAt: 100, live: { version: 3, publishedAt: 100, publishedBy: null }, ...overrides } }
}
const comparison = { liveSource: 'Changed elsewhere', draftSource: 'Draft text', liveVersion: 4, liveChanged: true, baseSource: 'Live', baseVersion: 3 }
const liveChanged = () => new HttpError('Live copy changed', 409, 'live_changed')
const publishDialog = (wrapper: VueWrapper) => wrapper.findComponent({ name: 'PublishDialog' })
const comparisonDialog = (wrapper: VueWrapper) => wrapper.findComponent({ name: 'LiveComparisonDialog' })
async function openPublish(wrapper: VueWrapper) { await wrapper.get('.document-actions button.primary').trigger('click'); await flushPromises() }
async function publishWith(wrapper: VueWrapper, note: string) {
  await publishDialog(wrapper).get('textarea').setValue(note)
  await publishDialog(wrapper).findAll('.modal-actions button').find(button => button.text() === 'Publish')!.trigger('click')
  await flushPromises()
}

it('publishing changes sends the note and the live version, then shows the refreshed status', async () => {
  hoisted.transport = vi.fn()
  const live = { ...publishedState({ draftDiffers: false, live: { version: 4, publishedAt: 200, publishedBy: null } }), liveVersion: 4 }
  vi.mocked(getPostDocument).mockResolvedValueOnce(publishedState()).mockResolvedValueOnce(live)
  const { wrapper, owner } = await mountEditor(markRaw(publishedState()))
  await openPublish(wrapper)
  expect(publishDialog(wrapper).props()).toMatchObject({ title: 'Publish changes', postTitle: 'Title' })
  expect(publishDialog(wrapper).props('audience')).toBeUndefined()
  await publishWith(wrapper, 'Fixed the night shift times')
  expect(publishPostDocument).toHaveBeenCalledExactlyOnceWith(ids.post, '1', expect.any(String), { note: 'Fixed the night shift times', expectedLiveVersion: 3 })
  // Before the publish, and for the status after it.
  expect(vi.mocked(getPostDocument).mock.calls).toEqual([[ids.post], [ids.post]])
  expect(publishDialog(wrapper).exists()).toBe(false)
  expect(wrapper.findComponent({ name: 'PostStatusPill' }).props('status')).toEqual(live.status)
  expect(owner.saved.value?.liveVersion).toBe(4)
})

it('publishing a post that was never published sends no live version and no empty note', async () => {
  hoisted.transport = vi.fn()
  const { wrapper } = await mountEditor(markRaw(postFixture()))
  await openPublish(wrapper)
  expect(publishDialog(wrapper).props('title')).toBe('Publish article')
  expect(publishDialog(wrapper).props('audience')).toEqual({ space: 'Blog', visibility: 'public' })
  await publishWith(wrapper, '')
  expect(publishPostDocument).toHaveBeenCalledExactlyOnceWith(ids.post, '1', expect.any(String), {})
})

it('a live_changed refusal opens the published-copy comparison', async () => {
  hoisted.transport = vi.fn()
  vi.mocked(publishPostDocument).mockRejectedValueOnce(liveChanged())
  vi.mocked(getLiveComparison).mockResolvedValue(comparison)
  const { wrapper } = await mountEditor(markRaw(publishedState()))
  await openPublish(wrapper)
  await publishWith(wrapper, 'Fixed the night shift times')
  expect(getLiveComparison).toHaveBeenCalledExactlyOnceWith(ids.post)
  expect(comparisonDialog(wrapper).props()).toMatchObject({ comparison, mode: 'outside' })
  expect(publishDialog(wrapper).exists()).toBe(false)
  expect(notice(wrapper)).toBe('')
  comparisonDialog(wrapper).vm.$emit('publish'); await flushPromises()
  expect(vi.mocked(publishPostDocument).mock.calls[1]).toEqual([ids.post, '1', expect.any(String), { note: 'Fixed the night shift times', expectedLiveVersion: 4 }])
  expect(comparisonDialog(wrapper).exists()).toBe(false)
})

it('publishing a post whose live copy changed shows the comparison first', async () => {
  hoisted.transport = vi.fn()
  vi.mocked(getLiveComparison).mockResolvedValue(comparison)
  vi.mocked(discardPostDraft).mockResolvedValue(publishedState({ draftDiffers: false }))
  const { wrapper } = await mountEditor(markRaw(publishedState({ liveChanged: true })))
  await openPublish(wrapper)
  expect(publishPostDocument).not.toHaveBeenCalled()
  expect(publishDialog(wrapper).exists()).toBe(false)
  expect(comparisonDialog(wrapper).props()).toMatchObject({ comparison, mode: 'outside' })
  comparisonDialog(wrapper).vm.$emit('discard'); await flushPromises()
  expect(discardPostDraft).toHaveBeenCalledExactlyOnceWith(ids.post, '1')
})

it('Publish my draft after the comparison sends the live version it showed', async () => {
  hoisted.transport = vi.fn()
  vi.mocked(getLiveComparison).mockResolvedValue(comparison)
  const { wrapper } = await mountEditor(markRaw(publishedState({ liveChanged: true })))
  await openPublish(wrapper)
  comparisonDialog(wrapper).vm.$emit('publish'); await flushPromises()
  expect(publishPostDocument).toHaveBeenCalledExactlyOnceWith(ids.post, '1', expect.any(String), { expectedLiveVersion: 4 })
})

it('Unpublish asks first and sends the live version', async () => {
  hoisted.transport = vi.fn()
  const { wrapper } = await mountEditor(markRaw(publishedState()))
  const confirm = () => wrapper.findComponent({ name: 'ConfirmModal' })
  ;(wrapper.vm as unknown as { confirmUnpublish(): void }).confirmUnpublish(); await flushPromises()
  expect(confirm().props()).toMatchObject({ title: 'Unpublish this post?', message: 'Readers will no longer see it.', confirmLabel: 'Unpublish', cancelLabel: 'Cancel', variant: 'danger' })
  confirm().vm.$emit('cancel'); await flushPromises()
  expect(confirm().exists()).toBe(false)
  expect(unpublishPostDocument).not.toHaveBeenCalled()
  ;(wrapper.vm as unknown as { confirmUnpublish(): void }).confirmUnpublish(); await flushPromises()
  confirm().vm.$emit('confirm'); await flushPromises()
  expect(unpublishPostDocument).toHaveBeenCalledExactlyOnceWith(ids.post, expect.any(String), 3)
  expect(confirm().exists()).toBe(false)
  expect(getPostDocument).toHaveBeenCalledExactlyOnceWith(ids.post)
  expect(notice(wrapper)).toBe('Post unpublished')
})

it('a live_changed refusal of Unpublish opens the published-copy comparison', async () => {
  hoisted.transport = vi.fn()
  vi.mocked(unpublishPostDocument).mockRejectedValueOnce(liveChanged())
  vi.mocked(getLiveComparison).mockResolvedValue(comparison)
  const { wrapper } = await mountEditor(markRaw(publishedState()))
  ;(wrapper.vm as unknown as { confirmUnpublish(): void }).confirmUnpublish(); await flushPromises()
  wrapper.findComponent({ name: 'ConfirmModal' }).vm.$emit('confirm'); await flushPromises()
  expect(comparisonDialog(wrapper).props()).toMatchObject({ comparison, mode: 'outside' })
  expect(notice(wrapper)).toBe('')
})

const confirmUnpublish = (wrapper: VueWrapper) => (wrapper.vm as unknown as { confirmUnpublish(): void }).confirmUnpublish()
async function unpublishNow(wrapper: VueWrapper) {
  confirmUnpublish(wrapper); await flushPromises()
  wrapper.findComponent({ name: 'ConfirmModal' }).vm.$emit('confirm'); await flushPromises()
}

it('a refused Unpublish reloads the post, so the next Unpublish sends the new live version', async () => {
  hoisted.transport = vi.fn()
  vi.mocked(unpublishPostDocument).mockRejectedValueOnce(liveChanged())
  vi.mocked(getLiveComparison).mockResolvedValue(comparison)
  vi.mocked(getPostDocument).mockResolvedValueOnce({ ...publishedState({ liveChanged: true, live: { version: 4, publishedAt: 200, publishedBy: null } }), liveVersion: 4 })
  const { wrapper, owner } = await mountEditor(markRaw(publishedState()))
  await unpublishNow(wrapper)
  expect(getPostDocument).toHaveBeenCalledExactlyOnceWith(ids.post)
  expect(owner.saved.value?.liveVersion).toBe(4)
  expect(comparisonDialog(wrapper).props('mode')).toBe('outside')
  comparisonDialog(wrapper).vm.$emit('close'); await flushPromises()
  await unpublishNow(wrapper)
  expect(vi.mocked(unpublishPostDocument).mock.calls.map(call => call[2])).toEqual([3, 4])
})

it('a refused publish reloads the post, so Publish changes then shows the comparison first', async () => {
  hoisted.transport = vi.fn()
  vi.mocked(publishPostDocument).mockRejectedValueOnce(liveChanged())
  vi.mocked(getLiveComparison).mockResolvedValue(comparison)
  vi.mocked(getPostDocument).mockResolvedValueOnce(publishedState()).mockResolvedValueOnce({ ...publishedState({ liveChanged: true, live: { version: 4, publishedAt: 200, publishedBy: null } }), liveVersion: 4 })
  const { wrapper } = await mountEditor(markRaw(publishedState()))
  await openPublish(wrapper)
  await publishWith(wrapper, '')
  comparisonDialog(wrapper).vm.$emit('close'); await flushPromises()
  await openPublish(wrapper)
  expect(publishDialog(wrapper).exists()).toBe(false)
  expect(comparisonDialog(wrapper).props('mode')).toBe('outside')
  expect(publishPostDocument).toHaveBeenCalledOnce()
})

it('Publish my draft sends no live version when the comparison has no live copy', async () => {
  hoisted.transport = vi.fn()
  vi.mocked(publishPostDocument).mockRejectedValueOnce(liveChanged())
  vi.mocked(getLiveComparison).mockResolvedValue({ ...comparison, liveSource: null, liveVersion: null })
  vi.mocked(getPostDocument).mockResolvedValueOnce(publishedState()).mockResolvedValueOnce(postFixture(documentFixture('Draft text')))
  const { wrapper } = await mountEditor(markRaw(publishedState()))
  await openPublish(wrapper)
  await publishWith(wrapper, 'Back online')
  comparisonDialog(wrapper).vm.$emit('publish'); await flushPromises()
  expect(vi.mocked(publishPostDocument).mock.calls.map(call => call[3])).toEqual([{ note: 'Back online', expectedLiveVersion: 3 }, { note: 'Back online' }])
})

it.each([
  ['a lost connection', new TypeError('Failed to fetch'), 'Unpublishing failed. Try again. Failed to fetch'],
  ['a refusal', new HttpError('Not allowed', 403), 'Unpublishing failed. Try again. Not allowed'],
])('a failed Unpublish after %s says so, not that the article was saved', async (_, reason, text) => {
  hoisted.transport = vi.fn()
  vi.mocked(unpublishPostDocument).mockRejectedValueOnce(reason)
  const { wrapper } = await mountEditor(markRaw(publishedState()))
  await unpublishNow(wrapper)
  expect(notice(wrapper)).toContain(text)
  expect(notice(wrapper)).not.toContain('Article saved')
})

/** A published post opened from its file, before this editor saved it. */
function publishedFile(overrides: Partial<PostDocumentState['status']> = {}) {
  return markRaw({ location: { space: 'blog', category: 'journal', slug: 'a-story' }, document: documentFixture('Draft text'), sourceHash: 'captured',
    status: { ...publishedState().status, live: { version: 5, publishedAt: 100, publishedBy: null }, ...overrides } })
}

it('a post opened from its file expects the live version its file status showed on its first publish', async () => {
  // The first save answers with another live version; the publish must still name the one the author saw.
  hoisted.transport = async flight => ({ ...publishedState(), document: flight.requested.document, liveVersion: 9 })
  const { wrapper } = await mountEditor(undefined, publishedFile())
  await openPublish(wrapper)
  expect(publishDialog(wrapper).props('title')).toBe('Publish changes')
  await publishWith(wrapper, '')
  expect(vi.mocked(publishPostDocument).mock.calls[0]![3]).toEqual({ expectedLiveVersion: 5 })
})

it('a post opened from its file whose live copy changed shows the comparison first', async () => {
  const saves: unknown[] = []
  hoisted.transport = async flight => { saves.push(flight); return { ...publishedState({ liveChanged: true }), document: flight.requested.document } }
  vi.mocked(getLiveComparison).mockResolvedValue(comparison)
  const { wrapper } = await mountEditor(undefined, publishedFile({ liveChanged: true }))
  await openPublish(wrapper)
  expect(saves).toHaveLength(1)
  expect(publishDialog(wrapper).exists()).toBe(false)
  expect(comparisonDialog(wrapper).props('mode')).toBe('outside')
  expect(publishPostDocument).not.toHaveBeenCalled()
})

it('Unpublish cannot be confirmed or opened while signed out', async () => {
  answers('signed_out')
  vi.stubGlobal('open', vi.fn())
  const { wrapper, owner } = await mountEditor(markRaw(publishedState()))
  confirmUnpublish(wrapper); await flushPromises()
  const confirm = () => wrapper.findComponent({ name: 'ConfirmModal' })
  expect(confirm().props('loading')).toBe(false)
  vi.useFakeTimers()
  owner.editMetadata({ summary: 'Typed before the session ended' })
  await waitForAutomaticSave()
  expect(wrapper.get('.signed-out-state').text()).toBe('Signed out')
  expect(confirm().props('loading')).toBe(true)
  confirm().vm.$emit('confirm'); await flushPromises()
  expect(unpublishPostDocument).not.toHaveBeenCalled()
  confirm().vm.$emit('cancel'); await flushPromises()
  confirmUnpublish(wrapper); await flushPromises()
  expect(confirm().exists()).toBe(false)
})

it('keeps Publish and Schedule off while a file uploads, and warns before the tab closes', async () => {
  const { wrapper } = await mountEditor(markRaw(postFixture()))
  const publish = () => wrapper.findAll('.document-actions button').find(button => button.text().startsWith('Publish now'))!
  const uploads = (count: number) => { wrapper.findComponent({ name: 'WritingEditor' }).vm.$emit('pendingUploads', count); return flushPromises() }
  const closing = () => { const event = new Event('beforeunload', { cancelable: true }); window.dispatchEvent(event); return event.defaultPrevented }
  await wrapper.find('button[aria-label="Article settings"]').trigger('click')
  wrapper.findComponent({ name: 'ManagedArticleSettings' }).vm.$emit('schedule')
  await flushPromises()
  await wrapper.get('input[type="datetime-local"]').setValue('2030-01-01T10:00')
  const schedule = () => wrapper.findAll('.modal-actions button').find(button => button.text() === 'Schedule')!
  expect(publish().attributes('aria-disabled')).toBeUndefined()
  expect(schedule().attributes('disabled')).toBeUndefined()
  expect(closing()).toBe(false)
  await uploads(1)
  expect(publish().attributes('aria-disabled')).toBe('true')
  expect(schedule().attributes('disabled')).toBeDefined()
  expect(closing()).toBe(true)
  await uploads(0)
  expect(publish().attributes('aria-disabled')).toBeUndefined()
  expect(schedule().attributes('disabled')).toBeUndefined()
  expect(closing()).toBe(false)
})

it('leaves Save draft and Article settings usable while a file uploads', async () => {
  const { wrapper } = await mountEditor(markRaw(postFixture()))
  const button = (label: string) => wrapper.findAll('button').find(button => button.text().startsWith(label))!
  wrapper.findComponent({ name: 'WritingEditor' }).vm.$emit('pendingUploads', 1); await flushPromises()
  expect(button('Publish now').attributes('aria-disabled')).toBe('true')
  expect(button('Save draft').attributes('aria-disabled')).toBeUndefined()
  expect(button('Save draft').attributes('disabled')).toBeUndefined()
  await button('Publish now').trigger('focus')
  expect(document.body.querySelector('[role="tooltip"]')?.textContent).toBe('Wait for 1 upload to finish')
  await button('Publish now').trigger('blur')
  wrapper.findComponent({ name: 'WritingEditor' }).vm.$emit('pendingUploads', 2); await flushPromises()
  await button('Publish now').trigger('focus')
  expect(document.body.querySelector('[role="tooltip"]')?.textContent).toBe('Wait for 2 uploads to finish')
  await button('Publish now').trigger('blur')
  wrapper.findComponent({ name: 'WritingEditor' }).vm.$emit('pendingUploads', 1); await flushPromises()
  await wrapper.find('button[aria-label="Article settings"]').trigger('click'); await flushPromises()
  // `busy` disables Done, Delete, Unpublish and the schedule row.
  expect(wrapper.findComponent({ name: 'ManagedArticleSettings' }).props('busy')).toBe(false)
})

it('holds Publish in the comparison while a file uploads, and leaves its other action usable', async () => {
  api.getLiveComparison.mockResolvedValue({ liveSource: 'Live text', draftSource: 'Draft text', liveVersion: 3, liveChanged: false, baseSource: null, baseVersion: null })
  const { wrapper } = await mountEditor(markRaw(postFixture()), undefined, ['LiveComparisonDialog'])
  wrapper.findComponent({ name: 'PostPageHeader' }).vm.$emit('viewChanges'); await flushPromises()
  const actions = () => wrapper.findComponent({ name: 'LiveComparisonDialog' }).findAll('.modal-actions button')
  expect(actions().map(button => button.text())).toEqual(['Cancel', 'Discard changes', 'Publish changes'])
  wrapper.findComponent({ name: 'WritingEditor' }).vm.$emit('pendingUploads', 1); await flushPromises()
  expect(actions()[2]!.attributes('disabled')).toBeDefined()
  expect(actions()[1]!.attributes('disabled')).toBeUndefined()
})

it('shows the scheduled time and a table source update time in the site locale', async () => {
  const dueAt = '2030-01-01T09:00:00Z', fetchedAt = '2026-11-01T12:00:00Z'
  vi.stubGlobal('fetch', vi.fn(async (url: string) => new Response(JSON.stringify(url.endsWith('/schedule')
    ? { version: '1', savedRevision: '1', state: 'waiting', dueAt, operationId: null } : []), { status: 200 })))
  useLocale().setLocale('de-DE')
  try {
    const state = postFixture()
    state.document = { ...state.document, tableSources: [{ version: 1, id: ids.binding, connectionId: ids.connection, connectionRevision: '1', resolution: 'linked',
      snapshot: { id: ids.snapshot, csvUtf8: 'A', sha256: 'a'.repeat(64), fetchedAt } }] }
    const { wrapper } = await mountEditor(markRaw(state))
    wrapper.findComponent({ name: 'WritingEditor' }).vm.$emit('requestTableSource', ids.binding)
    await flushPromises()
    expect(wrapper.get('.stub-dialog dl').text()).toContain(formatDateTime(fetchedAt, 'de-DE'))
    await wrapper.get('.stub-dialog .close-button').trigger('click')
    await wrapper.find('button[aria-label="Article settings"]').trigger('click')
    wrapper.findComponent({ name: 'ManagedArticleSettings' }).vm.$emit('schedule')
    await flushPromises()
    await wrapper.get('input[type="datetime-local"]').setValue('2030-01-01T10:00')
    await wrapper.findAll('.modal-actions button').find(button => button.text() === 'Schedule')!.trigger('click')
    await flushPromises()
    expect(notice(wrapper)).toContain(formatDateTime(dueAt, 'de-DE'))
  } finally { useLocale().setLocale(null) }
})

describe('scheduling an article again', () => {
  const dueAt = '2099-01-01T09:30:00Z', past = '2020-01-01T09:30:00Z'
  const blockedAt = (time: string): PostDocumentState => ({ ...postFixture(),
    schedule: { version: '4', savedRevision: '1', state: 'blocked', dueAt: time, operationId: null },
    status: { state: 'scheduleBlocked', draftDiffers: false, liveChanged: false, scheduledFor: time, invalidPublishAt: null, draftSavedAt: 100, live: null } })
  async function openSchedule(state: PostDocumentState) {
    const { wrapper } = await mountEditor(markRaw(state))
    await wrapper.find('button[aria-label="Article settings"]').trigger('click')
    wrapper.findComponent({ name: 'ManagedArticleSettings' }).vm.$emit('schedule')
    await flushPromises()
    return wrapper
  }
  const time = (wrapper: VueWrapper) => (wrapper.get('input[type="datetime-local"]').element as HTMLInputElement).value

  it('shows the stored time of a blocked article, and Schedule confirms it', async () => {
    const sent: Record<string, unknown>[] = []
    vi.stubGlobal('fetch', vi.fn(async (url: string, init?: RequestInit) => {
      if (!url.endsWith('/schedule')) return new Response('[]', { status: 200 })
      sent.push(JSON.parse(String(init?.body)))
      return new Response(JSON.stringify({ version: '5', savedRevision: '1', state: 'waiting', dueAt, operationId: null }), { status: 200 })
    }))
    const wrapper = await openSchedule(blockedAt(dueAt))
    expect(time(wrapper)).toBe(localTimeValue(dueAt))
    await wrapper.findAll('.modal-actions button').find(button => button.text() === 'Schedule')!.trigger('click')
    await flushPromises()
    expect(sent).toHaveLength(1)
    expect(new Date(String(sent[0]!.dueAt))).toEqual(new Date(dueAt))
    expect(sent[0]).toMatchObject({ expectedScheduleVersion: '4' })
  })

  it('shows the stored time of a published article with a blocked schedule', async () => {
    const state = publishedState()
    expect(time(await openSchedule({ ...state, schedule: blockedAt(dueAt).schedule }))).toBe(localTimeValue(dueAt))
  })

  it('leaves the field empty when the time of a blocked article has passed', async () => {
    expect(time(await openSchedule(blockedAt(past)))).toBe('')
  })

  it('drops a retried request whose time the server says has passed, and keeps the post', async () => {
    const sent: Record<string, unknown>[] = []
    vi.stubGlobal('fetch', vi.fn(async (url: string, init?: RequestInit) => {
      if (!url.endsWith('/schedule')) return new Response('[]', { status: 200 })
      sent.push(JSON.parse(String(init?.body)))
      if (sent.length === 1) throw new TypeError('Failed to fetch')
      return new Response(JSON.stringify({ code: 'invalid', error: 'The publish time has passed.' }), { status: 400 })
    }))
    const wrapper = await openSchedule(blockedAt(dueAt))
    const owner = (wrapper.vm as unknown as { owner: { document: unknown } }).owner
    const written = JSON.stringify(owner.document)
    const retry = () => wrapper.findAll('button').find(button => button.text() === 'Retry')
    await wrapper.findAll('.modal-actions button').find(button => button.text() === 'Schedule')!.trigger('click')
    await flushPromises()
    await retry()!.trigger('click')
    await flushPromises()
    expect(sent).toHaveLength(2)
    expect(sent[1]).toEqual(sent[0])
    expect(retry()).toBeUndefined()
    expect(notice(wrapper)).toBe('Article saved. The publish time has passed.')
    expect(JSON.stringify(owner.document)).toBe(written)
    await wrapper.find('button[aria-label="Article settings"]').trigger('click')
    wrapper.findComponent({ name: 'ManagedArticleSettings' }).vm.$emit('schedule')
    await flushPromises()
    expect(time(wrapper)).toBe(localTimeValue(dueAt))
  })
})
