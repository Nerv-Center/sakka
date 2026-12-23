import { afterEach, expect, it, vi } from 'vitest'
import { flushPromises, mount, type VueWrapper } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import { defineComponent, h, markRaw, ref } from 'vue'
import type { SaveFlight, PostDocumentState } from '../../editor/visual/save-flight'
import type { RecoveryOutcome, RecoveryStorage } from '../../editor/visual/recovery'
import { documentFixture, ids, memoryStorage, postFixture } from '../../composables/visual-post/test-fixtures'
import { getDraftSlotSource, getPostVersions, getPublishedVersionSource } from '../../api/post-documents'
import { formatDateTime, formatTime } from '../../utils/time-format'
import { listTableSources } from '../../api/table-sources'
import ManagedPostEditor from './ManagedPostEditor.vue'
import ManagedArticleSettings from './ManagedArticleSettings.vue'
import ManagedVersionsDialog from './ManagedVersionsDialog.vue'
import ManagedManuscriptHead from './ManagedManuscriptHead.vue'
import ManagedEditorNotice from './ManagedEditorNotice.vue'
import ManagedEditorDialog from './ManagedEditorDialog.vue'
import SourceDiff from './SourceDiff.vue'
import PostPageHeader from './PostPageHeader.vue'
import SignedOutDialog from './SignedOutDialog.vue'
import LiveComparisonDialog from './LiveComparisonDialog.vue'
import PostStatusPill from '../content/PostStatusPill.vue'
import type { PostStatus } from '../../api/generated'
import type { SaveState } from '../../composables/visual-post/header-state'
import { visibleStrings } from './visible-strings'
import { openGate, sessionGateKey } from '../../composables/visual-post/session-gate'

// Pseudo-locale: every value v becomes ⟦v⟧, so a string that bypasses the locale shows up unwrapped.
// The build compiles locale JSON to message ASTs: static text, or items that mix text and named parameters.
type Body = { static?: string; items?: object[]; cases?: Body[] }
type Leaf = { body: Body }
vi.mock('@/i18n/locales/post-page.en.json', async importOriginal => {
  const wrapBody = (body: Body): Body => body.static !== undefined ? { ...body, static: `⟦${body.static}⟧` }
    : body.items ? { ...body, items: [{ type: 3, value: '⟦' }, ...body.items, { type: 3, value: '⟧' }] }
    : { ...body, cases: body.cases?.map(wrapBody) }
  const wrap = (value: object): object => 'body' in value
    ? { ...value, body: wrapBody((value as Leaf).body) }
    : Object.fromEntries(Object.entries(value).map(([key, child]) => [key, wrap(child as object)]))
  const original = await importOriginal<{ default: object }>()
  return { default: wrap(original.default) }
})

const hoisted = vi.hoisted(() => ({ transport: undefined as unknown as (flight: SaveFlight) => Promise<PostDocumentState>, storage: undefined as undefined | RecoveryStorage }))
vi.mock('../../composables/useVisualPostDocument', async importOriginal => {
  const original = await importOriginal<typeof import('../../composables/useVisualPostDocument')>()
  const { createRecoveryStore } = await import('../../editor/visual/recovery')
  return { ...original, useVisualPostDocument: (options: Parameters<typeof original.useVisualPostDocument>[0]) =>
    original.useVisualPostDocument({ ...options, recovery: createRecoveryStore(hoisted.storage ?? memoryStorage()), transport: flight => hoisted.transport(flight) }) }
})
vi.mock('../../api/post-documents', async importOriginal => ({
  ...await importOriginal<typeof import('../../api/post-documents')>(),
  getPostVersions: vi.fn(), getDraftSlotSource: vi.fn(), getPublishedVersionSource: vi.fn(),
  getRevisionDocument: async () => (await import('../../composables/visual-post/test-fixtures')).documentFixture('Saved'),
  publishPostDocument: vi.fn(async () => ({ id: 'operation', status: 'queued', revision: 2, details: null })),
  unpublishPostDocument: vi.fn(async () => ({ id: 'operation', status: 'succeeded', revision: 2, details: null })),
  getPostDocument: vi.fn(async () => (await import('../../composables/visual-post/test-fixtures')).postFixture()),
}))
vi.mock('../../api/table-sources', () => ({ listTableSources: vi.fn() }))
// Article settings lists the space's posts for its parent post.
vi.mock('../../api/client', async importOriginal => ({ ...await importOriginal<typeof import('../../api/client')>(),
  listPostsLight: vi.fn(async () => [{ title: 'The first winter', slug: 'first-winter', category_slug: 'journal', parent_category: null, parent_slug: null, tags: [], updated_at: 0 }]) }))
vi.mock('../../composables/visual-post/preview', () => ({
  createDocumentPreview: () => ({ state: ref({ status: 'idle' }), html: ref(''), compile() {}, invalidate() {}, setEnabled() {}, dispose() {} }),
}))
vi.mock('../../composables/visual-post/refresh', () => ({
  createTableRefresh: () => ({ states: ref({}), refresh() {}, dispose() {} }),
}))

// WritingEditor and its toolbar have their own locale; the page under test is what surrounds them.
const writing = defineComponent({ name: 'WritingEditor', inheritAttrs: false, setup(_, { expose, slots }) {
  expose({ settled: async () => {}, composing: () => false, selection: () => ({ anchor: 0, head: 0, affinity: 'after' }), undo() {}, redo() {}, focus() {} })
  return () => h('div', [slots.notices?.(), slots.head?.()])
} })
const toolbar = defineComponent({ name: 'ManagedWritingToolbar', setup: () => () => h('div') })
// The Versions dialog takes the gate the post page provides.
const global = { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })], stubs: { WritingEditor: writing, ManagedWritingToolbar: toolbar }, provide: { [sessionGateKey]: openGate } }
const wrappers: VueWrapper[] = []
afterEach(() => { hoisted.storage = undefined; wrappers.splice(0).forEach(wrapper => wrapper.unmount()); document.body.innerHTML = ''; vi.unstubAllGlobals(); vi.clearAllMocks() })
function keep<T extends VueWrapper>(wrapper: T) { wrappers.push(wrapper); return wrapper }

// Values the page shows but does not own: names, dates, file names and the server's own wording.
const dates = [100_000, 200_000, 300_000, '2026-11-01T12:00:00Z'].map(value => formatDateTime(value, 'en')), times = [100_000, 200_000].map(value => formatTime(value, 'en'))
const data = ['A', 'さ', 'Sakka', 'Notes', 'Ada', 'Journal', 'journal', 'Title', 'Untitled', 'a-story', 'a-story', 'Exact source 7', 'Exact source 6', 'Saved', 'offline', 'Quota exceeded',
  'save', 'Ada Lovelace', 'Notes', '2', '7', '6', '1', ...dates, 'alpha', 'beta', 'gamma', 'delta', ...times, 'J', 'Jonas Berg', '/journal/', '/journal/a-story', '/journal/moved', 'cat.png', 'blog/cat.png', 'The first winter', 'journal / first-winter']

const props = { userId: '7', author: 'Ada', username: 'ada', space: 'blog', spaceName: 'Notes', category: 'journal', categories: [{ slug: 'journal', name: 'Journal' }], defaultLicense: 'CC BY 4.0', draftSessionId: ids.draft }
async function mountEditor(options: { initial?: PostDocumentState; space?: string; settle?: boolean } = {}) {
  hoisted.transport = async flight => ({ ...postFixture(flight.requested.document), location: { space: 'blog', category: 'journal', slug: 'a-story' } })
  const wrapper = keep(mount(ManagedPostEditor, { props: { ...props, ...(options.space ? { space: options.space } : {}), ...(options.initial ? { initial: markRaw(options.initial) } : {}) },
    global: { ...global, stubs: { ...global.stubs, ManagedEditorDialog: defineComponent({ name: 'ManagedEditorDialog', props: { title: String, closeLabel: String }, setup: (p, { slots }) => () => h('div', [h('h2', p.title), h('button', { 'aria-label': p.closeLabel }), slots.default?.()]) }) } }, attachTo: document.body }))
  if (options.settle !== false) await flushPromises()
  return wrapper
}
const settingsButton = (wrapper: VueWrapper) => wrapper.findAll('.managed-rail button')[2]!
const button = (wrapper: VueWrapper, name: string) => wrapper.findAll('button').find(item => item.text().includes(name))!
const withTableSource = () => {
  const state = postFixture(), connection = ids.connection
  state.document = { ...state.document, tableSources: [{ version: 1, id: ids.binding, connectionId: connection, connectionRevision: '1', resolution: 'linked',
    snapshot: { id: ids.snapshot, csvUtf8: 'A', sha256: 'a'.repeat(64), fetchedAt: '2026-11-01T12:00:00Z' } }] }
  return state
}
const outcome = (): RecoveryOutcome => ({ operation: 'save', saved: false, error: new Error('Quota exceeded'), fallback: { saved: true, storage: 'memory' } })
async function mountVersions(after?: (wrapper: VueWrapper) => Promise<void>) {
  const person = { id: 7, name: 'Ada Lovelace' }
  vi.mocked(getPostVersions).mockResolvedValue({ published: [{ version: 1, revision: '6', publishedAt: 100_000, publishedBy: person, note: 'Notes', origin: 'editor', live: true, draft: false }],
    drafts: [7, 4].map((revision, index) => ({ slot: index + 1, revision: String(revision), savedAt: 300_000 - index * 100_000, savedBy: person, current: index === 0, kept: false })), publishedTotal: 1 })
  vi.mocked(getDraftSlotSource).mockResolvedValue({ source: 'Exact source 7', previousSource: 'Exact source 6' })
  vi.mocked(getPublishedVersionSource).mockResolvedValue({ source: 'Exact source 6', previousSource: null })
  const wrapper = keep(mount(ManagedVersionsDialog, { props: { postId: ids.post, space: 'blog', schedule: schedule('waiting') }, global, attachTo: document.body }))
  await flushPromises()
  await after?.(wrapper)
  return wrapper.element
}
const schedule = (state: 'waiting' | 'admitted' | 'blocked' | 'cancelled') => ({ version: '3', savedRevision: '4', state, dueAt: '2026-11-01T12:00:00Z', operationId: null })
const mountSettings = (saved: boolean, scheduled?: ReturnType<typeof schedule>, addressInUse = false) => async () => keep(mount(ManagedArticleSettings, {
  props: { metadata: { ...documentFixture().metadata, cover: saved ? 'blog/cat.png' : null }, slug: 'a-story', category: 'journal', categories: [{ slug: 'journal', name: 'Journal' }, { slug: 'notes', name: 'Notes' }], schedule: scheduled ?? null, saved, addressInUse,
    status: saved ? postStatus() : null, versionCounts: saved ? { published: 4, drafts: 5 } : null, defaultLicense: 'CC BY 4.0', space: 'blog',
    media: { list: async () => [], resolve: async () => '/media/blog/cat.png', upload: async () => { throw new Error('not used') } } },
  global: { ...global, stubs: { ManagedEditorDialog: defineComponent({ name: 'ManagedEditorDialog', props: { title: String, closeLabel: String }, setup: (p, { slots }) => () => h('div', [h('h2', p.title), h('button', { 'aria-label': p.closeLabel }), slots.default?.()]) }) } }, attachTo: document.body })).element

// Eight unchanged lines on each side of one changed line, so each run folds.
const sourceLines = (changed: string) => [...Array(8).fill('alpha'), changed, ...Array(8).fill('delta')].join(String.fromCharCode(10))

const header = (saveState: SaveState, primaryLabel: 'publish_now' | 'publish_changes' = 'publish_now', opensSignedOutDialog = false) => async () =>
  keep(mount(PostPageHeader, { props: { spaceName: 'Notes', saveState, primaryLabel, opensSignedOutDialog }, global })).element
const signedOutDialog = (props: Partial<InstanceType<typeof SignedOutDialog>['$props']> = {}) => async () =>
  keep(mount(SignedOutDialog, { props: { reason: 'user_changed', account: { name: 'Ada', username: 'ada' }, other: { name: 'Jonas Berg', username: 'jberg' }, before: sourceLines('beta'), after: sourceLines('gamma'),
    unsaved: true, savedAt: 100_000, neverSaved: false, copy: { at: 200_000_000 }, beforeMetadata: documentFixture().metadata, afterMetadata: documentFixture().metadata,
    defaultLicense: 'CC BY 4.0', ...props } as InstanceType<typeof SignedOutDialog>['$props'], global, attachTo: document.body })).element

const postStatus = (overrides: Partial<PostStatus> = {}): PostStatus => ({ state: 'published', draftDiffers: true, liveChanged: false, scheduledFor: null, invalidPublishAt: null, draftSavedAt: 100,
  live: { version: 3, publishedAt: 100, publishedBy: { id: 7, name: 'Ada Lovelace' } }, ...overrides })
const pill = (status: PostStatus, open = false) => async () => {
  const wrapper = keep(mount(PostStatusPill, { props: { status, interactive: true }, global, attachTo: document.body }))
  if (open) { await wrapper.get('button').trigger('click'); await flushPromises() }
  return document.body
}
const comparison = (mode: 'draft' | 'outside') => async () =>
  keep(mount(LiveComparisonDialog, { props: { comparison: { liveSource: 'alpha', draftSource: 'beta', liveVersion: 3, liveChanged: false, baseSource: null, baseVersion: null }, mode }, global, attachTo: document.body })).element

const components: [string, () => Promise<Element>][] = [
  ['PostStatusPill published with changes', pill(postStatus())],
  ['PostStatusPill with its popover open', pill(postStatus(), true)],
  ['PostStatusPill with its popover open and no publisher', pill(postStatus({ live: { version: 3, publishedAt: 100, publishedBy: null } }), true)],
  ['PostStatusPill for a draft', pill(postStatus({ state: 'draft', live: null }))],
  ['PostStatusPill for a scheduled post', pill(postStatus({ state: 'scheduled', live: null, scheduledFor: '2026-11-14T09:00:00Z', invalidPublishAt: null }))],
  ['PostStatusPill for a blocked schedule', pill(postStatus({ state: 'scheduleBlocked', live: null, scheduledFor: '2026-11-14T09:00:00Z' }))],
  ['LiveComparisonDialog comparing the draft', comparison('draft')],
  ['LiveComparisonDialog for changes made outside the editor', comparison('outside')],
  ['PostPageHeader with a published status', async () => keep(mount(PostPageHeader, { props: { spaceName: 'Notes', saveState: 'saved', primaryLabel: 'publish_changes', status: postStatus() }, global })).element],
  ...(['not_saved', 'saving', 'saved', 'failed', 'signed_out'] as const).map((state): [string, () => Promise<Element>] => [`PostPageHeader ${state}`, header(state)]),
  ['PostPageHeader with published changes to publish', header('saved', 'publish_changes')],
  ...(['signed_out', 'user_changed'] as const).map((state): [string, () => Promise<Element>] => [`PostPageHeader ${state} on the post page`, header(state, 'publish_now', true)]),
  ['SignedOutDialog for another user with unsaved changes', signedOutDialog()],
  ['SignedOutDialog signed out with a post never saved and no browser copy', signedOutDialog({ reason: 'signed_out', before: '', savedAt: null, neverSaved: true, copy: 'none' })],
  ['SignedOutDialog with a copy only in this tab', signedOutDialog({ copy: 'tab_only' })],
  ['SignedOutDialog with every change saved', signedOutDialog({ unsaved: false })],
  ['SignedOutDialog after a download with the text only', signedOutDialog({ textOnly: true })],
  ['SignedOutDialog with settings changed', signedOutDialog({ after: sourceLines('beta'), beforeMetadata: documentFixture().metadata, afterMetadata: { ...documentFixture().metadata,
    title: 'Untitled', summary: 'Saved', tags: ['Notes'], visibility: 'private', cover: 'blog/cat.png', sticky: true, parentCategory: 'journal', parentSlug: 'a-story' } })],
  ['SignedOutDialog with the text and a setting changed', signedOutDialog({ beforeMetadata: { ...documentFixture().metadata, byline: 'Ada' }, afterMetadata: documentFixture().metadata })],
  ['ManagedPostEditor with a saved article', async () => (await mountEditor({ initial: postFixture() })).element],
  ['ManagedPostEditor with an unsaved article', async () => (await mountEditor()).element],
  ['ManagedPostEditor while the draft loads', async () => (await mountEditor({ settle: false })).element],
  ['ManagedPostEditor when the article cannot be opened', async () => (await mountEditor({ initial: postFixture(), space: 'elsewhere' })).element],
  ['ManagedPostEditor with unsaved changes and a missing title', async () => {
    const wrapper = await mountEditor()
    await button(wrapper, 'Save').trigger('click'); await flushPromises()
    expect(wrapper.find('.editor-notice').exists()).toBe(true)
    return wrapper.element
  }],
  ['ManagedPostEditor with a stored recovery copy', async () => {
    const wrapper = await mountEditor({ initial: postFixture() })
    const owner = (wrapper.vm as unknown as { owner: import('../../composables/useVisualPostDocument').VisualPostDocument }).owner
    owner.editMetadata({ title: 'Changed' }); await owner.flushRecovery(); await flushPromises()
    expect(wrapper.find('.editor-notice').exists()).toBe(true)
    return wrapper.element
  }],
  ['ManagedPostEditor with restored changes', async () => {
    const storage = memoryStorage()
    void storage.write(JSON.stringify(['7', 'blog', 'post', ids.post]), { version: 1, baseRevision: '1', snapshot: { revision: 3, document: documentFixture('Unsent') } })
    hoisted.storage = storage
    const wrapper = await mountEditor({ initial: postFixture() })
    expect(wrapper.findAll('.editor-notice button')).toHaveLength(1)
    return wrapper.element
  }],
  ['ManagedPostEditor publish dialog', async () => {
    const wrapper = await mountEditor({ initial: postFixture() })
    await wrapper.get('.document-actions button.primary').trigger('click')
    expect(wrapper.find('.publish-article-title').exists()).toBe(true)
    return wrapper.element
  }],
  ['ManagedPostEditor publish dialog for a published post', async () => {
    const wrapper = await mountEditor({ initial: { ...postFixture(), liveVersion: 3, status: postStatus() } })
    await wrapper.get('.document-actions button.primary').trigger('click')
    expect(wrapper.find('textarea[maxlength="500"]').exists()).toBe(true)
    return wrapper.element
  }],
  ['ManagedPostEditor schedule dialog', async () => {
    const wrapper = await mountEditor({ initial: postFixture() })
    await settingsButton(wrapper).trigger('click')
    wrapper.findComponent(ManagedArticleSettings).vm.$emit('schedule'); await flushPromises()
    expect(wrapper.find('input[type="datetime-local"]').exists()).toBe(true)
    return wrapper.element
  }],
  ['ManagedPostEditor table source dialog', async () => {
    vi.mocked(listTableSources).mockResolvedValue([{ id: ids.connection, label: 'Ada Lovelace' } as never])
    const wrapper = await mountEditor({ initial: withTableSource() })
    wrapper.findComponent({ name: 'WritingEditor' }).vm.$emit('requestTableSource', ids.binding)
    await flushPromises()
    expect(wrapper.text()).toContain('Ada Lovelace')
    return wrapper.element
  }],
  ['ManagedPostEditor table source dialog when the sources cannot be listed', async () => {
    vi.mocked(listTableSources).mockRejectedValue(new Error('offline'))
    const wrapper = await mountEditor({ initial: withTableSource() })
    wrapper.findComponent({ name: 'WritingEditor' }).vm.$emit('requestTableSource', ids.binding)
    await flushPromises()
    expect(wrapper.find('.field-error').exists()).toBe(true)
    return wrapper.element
  }],
  ['ManagedArticleSettings for an unsaved article', mountSettings(false)],
  ['ManagedArticleSettings with an address in use', mountSettings(true, undefined, true)],
  ['ManagedArticleSettings with the post list open', async () => {
    const element = await mountSettings(true)()
    const wrapper = wrappers.at(-1)!
    await wrapper.findAll('[role="group"] button').find(item => item.text() === '⟦Change⟧' && item.attributes('aria-expanded') !== undefined)!.trigger('click'); await flushPromises()
    expect(wrapper.find('[role="listbox"]').exists()).toBe(true)
    return element
  }],
  ['ManagedArticleSettings with no matching posts', async () => {
    const element = await mountSettings(true)()
    const wrapper = wrappers.at(-1)!
    await wrapper.findAll('[role="group"] button').find(item => item.text() === '⟦Change⟧' && item.attributes('aria-expanded') !== undefined)!.trigger('click'); await flushPromises()
    await wrapper.get('input[role="combobox"]').setValue('zzz')
    expect(wrapper.find('[data-testid="parent-option-empty"]').exists()).toBe(true)
    return element
  }],
  ['ManagedPostEditor asking before a published post changes address', async () => {
    const wrapper = await mountEditor({ initial: { ...postFixture(), liveVersion: 3, status: postStatus() } })
    await settingsButton(wrapper).trigger('click')
    wrapper.findComponent(ManagedArticleSettings).vm.$emit('apply', { location: { category: 'journal', slug: 'moved' }, metadata: {} }); await flushPromises()
    expect(wrapper.text()).toContain('/journal/moved')
    return wrapper.element
  }],
  ['ManagedArticleSettings with a waiting schedule', mountSettings(true, schedule('waiting'))],
  ['ManagedArticleSettings with a blocked schedule', mountSettings(true, schedule('blocked'))],
  ['ManagedArticleSettings with a queued schedule', mountSettings(true, schedule('admitted'))],
  ['ManagedArticleSettings with a cancelled schedule', mountSettings(true, schedule('cancelled'))],
  ['ManagedVersionsDialog', () => mountVersions()],
  ['ManagedVersionsDialog showing the preview', () => mountVersions(async wrapper => {
    await wrapper.findAll('[role="tab"]')[1]!.trigger('click'); await flushPromises()
  })],
  ['ManagedVersionsDialog when the history cannot be loaded', async () => {
    vi.mocked(getPostVersions).mockRejectedValue(new Error('offline'))
    const wrapper = keep(mount(ManagedVersionsDialog, { props: { postId: ids.post, space: 'blog', schedule: null }, global, attachTo: document.body }))
    await flushPromises()
    expect(wrapper.find('[role="alert"]').exists()).toBe(true)
    return wrapper.element
  }],
  ['ManagedVersionsDialog with no versions', async () => {
    vi.mocked(getPostVersions).mockResolvedValue({ published: [], drafts: [], publishedTotal: 0 })
    const wrapper = keep(mount(ManagedVersionsDialog, { props: { postId: ids.post, space: 'blog', schedule: null }, global, attachTo: document.body }))
    await flushPromises()
    return wrapper.element
  }],
  ['ManagedManuscriptHead', async () => keep(mount(ManagedManuscriptHead, { props: { metadata: { ...documentFixture().metadata, title: '', byline: 'Ada Lovelace' }, category: 'journal', readingMinutes: 2 }, global })).element],
  ['ManagedEditorNotice with every action', async () => keep(mount(ManagedEditorNotice, { props: { message: '⟦Newer⟧', conflict: true, pending: true, discard: true, recovery: outcome() }, global })).element],
  ['ManagedEditorNotice with details of a recovery copy saved on this device', async () => keep(mount(ManagedEditorNotice, { props: { message: '⟦x⟧', recovery: { ...outcome(), saved: true } }, global })).element],
  ['ManagedEditorNotice with details of a recovery copy that was not saved', async () => keep(mount(ManagedEditorNotice, { props: { message: '⟦x⟧', recovery: { ...outcome(), fallback: { saved: false, storage: null } } }, global })).element],
  ['SourceDiff in the unified layout with a fold', async () => keep(mount(SourceDiff, { props: { before: sourceLines('beta'), after: sourceLines('gamma'), layout: 'unified' }, global })).element],
  ['SourceDiff in the columns layout with both labels', async () => keep(mount(SourceDiff, { props: { before: sourceLines('beta'), after: sourceLines('gamma'), layout: 'columns', beforeLabel: '⟦Published now⟧', afterLabel: '⟦Your draft⟧' }, global })).element],
  ['ManagedEditorDialog', async () => keep(mount(ManagedEditorDialog, { props: { title: '⟦Versions⟧', closeLabel: '⟦Close versions⟧' }, global, attachTo: document.body })).element],
]

it.each(components)('%s takes every visible string from the locale', async (_, mountIt) => {
  const strings = visibleStrings(await mountIt())
  expect(strings.length).toBeGreaterThan(0)
  expect(strings.filter(value => !/^⟦.*⟧$/.test(value) && !data.includes(value))).toEqual([])
})

it.each([[false, '⟦Delete this article?⟧'], [true, '⟦Delete this article? Unsaved changes will be lost.⟧']])('takes the delete confirmation from the locale with unsaved changes %s', async (dirty, text) => {
  const confirm = vi.fn(() => false); vi.stubGlobal('confirm', confirm)
  const wrapper = await mountEditor({ initial: postFixture() })
  if (dirty) (wrapper.vm as unknown as { owner: { editMetadata(patch: object): void } }).owner.editMetadata({ summary: 'Not saved yet' })
  await settingsButton(wrapper).trigger('click')
  wrapper.findComponent(ManagedArticleSettings).vm.$emit('delete'); await flushPromises()
  expect(confirm).toHaveBeenCalledExactlyOnceWith(text)
})

it('takes the restore confirmation from the locale', async () => {
  const confirm = vi.fn(() => false); vi.stubGlobal('confirm', confirm)
  const wrapper = await mountEditor({ initial: postFixture() })
  await button(wrapper, 'Versions').trigger('click')
  wrapper.findComponent(ManagedVersionsDialog).vm.$emit('restore', { draftSlot: 2 }); await flushPromises()
  expect(confirm).toHaveBeenCalledExactlyOnceWith('⟦Restore this saved version as the current draft? Unsaved changes will be replaced.⟧')
})

it('takes the Unpublish confirmation and its notice from the locale', async () => {
  const wrapper = await mountEditor({ initial: { ...postFixture(), liveVersion: 3, status: postStatus() } })
  ;(wrapper.vm as unknown as { confirmUnpublish(): void }).confirmUnpublish(); await flushPromises()
  const confirm = wrapper.findComponent({ name: 'ConfirmModal' })
  expect(confirm.props()).toMatchObject({ title: '⟦Unpublish this post?⟧', message: '⟦Readers will no longer see it.⟧', confirmLabel: '⟦Unpublish⟧', cancelLabel: '⟦Cancel⟧' })
  confirm.vm.$emit('confirm'); await flushPromises()
  expect(wrapper.get('.editor-notice').text()).toContain('⟦Post unpublished⟧')
})
