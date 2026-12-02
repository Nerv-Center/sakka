import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { openGate, sessionGateKey } from '../../composables/visual-post/session-gate'
import { flushPromises, mount, type VueWrapper } from '@vue/test-utils'
import { ref } from 'vue'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import ManagedVersionsDialog from './ManagedVersionsDialog.vue'
import SourceDiff from './SourceDiff.vue'
import PreviewFrame from './PreviewFrame.vue'
import { deferred, documentFixture } from '../../composables/visual-post/test-fixtures'
import { downloadDocumentRevision, getDraftSlotSource, getPostVersions, getPublishedVersionSource, getRevisionDocument } from '../../api/post-documents'
import { createDocumentPreview } from '../../composables/visual-post/preview'
import { formatDateTime } from '../../utils/time-format'
import type { DraftSlotEntry, PostSchedule, PublishedVersion, VersionList } from '../../api/generated'
import type { SourceSession } from '../../editor/visual/document-types'

// happy-dom has no popover API; the fake toggles AnchoredPanel from its trigger.
vi.mock('mood-web/vue', async importOriginal => ({ ...await importOriginal<typeof import('mood-web/vue')>(), usePopover: (await import('../../../test/fake-use-popover')).fakeUsePopover() }))
vi.mock('../../api/post-documents', () => ({ getPostVersions: vi.fn(), getDraftSlotSource: vi.fn(), getPublishedVersionSource: vi.fn(), getRevisionDocument: vi.fn(), downloadDocumentRevision: vi.fn() }))
vi.mock('../../composables/visual-post/preview', () => ({ createDocumentPreview: vi.fn() }))

const mara = { id: 7, name: 'Mara Lindqvist' }, jon = { id: 8, name: 'Jon Ekberg' }
const day = 86_400, start = 1_794_300_000
const published = (version: number, overrides: Partial<PublishedVersion> = {}): PublishedVersion => ({ version, revision: String(version * 10), publishedAt: start + version * day,
  publishedBy: mara, note: null, origin: 'editor', live: false, draft: false, ...overrides })
const draft = (slot: number, overrides: Partial<DraftSlotEntry> = {}): DraftSlotEntry => ({ slot, revision: String(100 - slot), savedAt: start + (20 - slot) * day,
  savedBy: mara, current: slot === 1, kept: false, ...overrides })
const list = (): VersionList => ({ published: [published(3, { note: "Added the guards' rota", live: true }), published(2, { publishedBy: jon }), published(1, { note: 'First version' })],
  drafts: [draft(1), draft(2), draft(3, { savedBy: null })], publishedTotal: 3 })

const wrappers: VueWrapper[] = []
beforeEach(() => {
  vi.mocked(getPostVersions).mockImplementation(async () => list())
  vi.mocked(getDraftSlotSource).mockImplementation(async (_id, slot) => ({ source: `Draft ${slot}\nshared`, previousSource: slot === 3 ? 'Published\nshared' : `Draft ${slot + 1}\nshared` }))
  vi.mocked(getPublishedVersionSource).mockImplementation(async (_id, version) => ({ source: `Published ${version}\nshared`, previousSource: version === 1 ? null : `Published ${version - 1}\nshared` }))
  vi.mocked(getRevisionDocument).mockImplementation(async (_id, revision) => documentFixture(`Saved ${revision}`))
})
afterEach(() => { wrappers.splice(0).forEach(wrapper => wrapper.unmount()); document.body.innerHTML = ''; vi.clearAllMocks(); vi.restoreAllMocks(); vi.unstubAllGlobals() })

async function mountDialog(props: { schedule?: PostSchedule | null; busy?: boolean } = {}) {
  const wrapper = mount(ManagedVersionsDialog, { props: { postId: 'post', space: 'blog', schedule: props.schedule ?? null, busy: props.busy },
    global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })], provide: { [sessionGateKey]: openGate } }, attachTo: document.body })
  wrappers.push(wrapper)
  await flushPromises()
  return wrapper
}
/** Previews that report a compiled body `A`, recorded with their options. */
function fakePreviews() {
  const previews: { options: Parameters<typeof createDocumentPreview>[0]; setEnabled: ReturnType<typeof vi.fn>; dispose: ReturnType<typeof vi.fn> }[] = []
  vi.mocked(createDocumentPreview).mockImplementation(options => {
    const setEnabled = vi.fn(), dispose = vi.fn()
    previews.push({ options, setEnabled, dispose })
    return { state: ref({ status: 'current', revision: 0, dependencyKey: 'k', lastGood: { revision: 0, dependencyKey: 'k', html: 'A' } }), html: ref('A'), frame: ref(''), compile: vi.fn(), invalidate: vi.fn(), setEnabled, dispose } as unknown as ReturnType<typeof createDocumentPreview>
  })
  return previews
}
const tab = (wrapper: VueWrapper, name: string) => wrapper.findAll('[role="tab"]').find(item => item.text() === name)!
const date = (seconds: number | string) => formatDateTime(seconds, 'en')
const rows = (wrapper: VueWrapper) => wrapper.findAll('nav .version-row')
const row = (wrapper: VueWrapper, text: string) => rows(wrapper).find(item => item.text().includes(text))!
const button = (wrapper: VueWrapper, name: string) => wrapper.findAll('button').find(item => item.text() === name)!

it('lists published versions with person and note, and drafts with Latest', async () => {
  const wrapper = await mountDialog()
  expect(wrapper.findAll('nav .version-group').map(group => group.text())).toEqual(['Published', 'Drafts'])
  expect(rows(wrapper).map(item => [...item.element.querySelectorAll('strong, .version-mark, .version-person, .version-note')].map(part => part.textContent))).toEqual([
    [date(start + 3 * day), 'Mara Lindqvist', "Added the guards' rota"],
    [date(start + 2 * day), 'Jon Ekberg'],
    [date(start + day), 'Mara Lindqvist', 'First version'],
    [date(start + 19 * day), 'Latest', 'Mara Lindqvist'],
    [date(start + 18 * day), 'Mara Lindqvist'],
    [date(start + 17 * day)],
  ])
  expect(rows(wrapper).filter(item => item.text().includes('Latest'))).toHaveLength(1)
})

it('marks the scheduled draft with Will publish on', async () => {
  const schedule: PostSchedule = { version: '4', savedRevision: '98', state: 'waiting', dueAt: '2026-11-14T09:00:00Z', operationId: null }
  const wrapper = await mountDialog({ schedule })
  const marked = rows(wrapper).filter(item => item.text().includes('Will publish on'))
  expect(marked).toHaveLength(1)
  expect(marked[0]!.text()).toContain(`Will publish on ${date('2026-11-14T09:00:00Z')}`)
  expect(marked[0]!.text()).toContain(date(draft(2).savedAt))
  expect(marked[0]!.find('.i-carbon-time').exists()).toBe(true)
  for (const state of ['blocked', 'cancelled', 'admitted'] as const) {
    await wrapper.setProps({ schedule: { ...schedule, state } })
    expect(wrapper.text()).not.toContain('Will publish on')
  }
})

it('opens on Changes, compared with the previous version', async () => {
  const wrapper = await mountDialog()
  expect(wrapper.get('[role="tab"][aria-selected="true"]').text()).toBe('Changes')
  expect(row(wrapper, 'Latest').attributes('aria-current')).toBe('true')
  expect(getDraftSlotSource).toHaveBeenCalledExactlyOnceWith('post', 1)
  expect(wrapper.get('.version-compared').text()).toBe(`Compared with ${date(draft(2).savedAt)}`)
  expect(wrapper.getComponent(SourceDiff).props()).toMatchObject({ before: 'Draft 2\nshared', after: 'Draft 1\nshared', layout: 'unified' })
  await row(wrapper, date(draft(3).savedAt)).trigger('click'); await flushPromises()
  expect(wrapper.get('.version-compared').text()).toBe('Compared with the published version')
  await row(wrapper, 'Jon Ekberg').trigger('click'); await flushPromises()
  expect(getPublishedVersionSource).toHaveBeenLastCalledWith('post', 2)
  expect(wrapper.get('.version-compared').text()).toBe(`Compared with ${date(published(1).publishedAt)}`)
  await row(wrapper, 'First version').trigger('click'); await flushPromises()
  expect(wrapper.find('.version-compared').exists()).toBe(false)
  expect(wrapper.getComponent(SourceDiff).props()).toMatchObject({ before: '', after: 'Published 1\nshared' })
  expect(wrapper.findAll('.diff-line.added')).toHaveLength(2)
})

it('Restore as draft emits the selected source', async () => {
  const wrapper = await mountDialog()
  await rows(wrapper)[4]!.trigger('click'); await flushPromises()
  await button(wrapper, 'Restore as draft').trigger('click')
  await row(wrapper, 'Jon Ekberg').trigger('click'); await flushPromises()
  await button(wrapper, 'Restore as draft').trigger('click')
  expect(wrapper.emitted('restore')).toEqual([[{ draftSlot: 2 }], [{ publishedVersion: 2 }]])
})

it('Restore as draft is disabled for the current draft', async () => {
  const wrapper = await mountDialog()
  expect(button(wrapper, 'Restore as draft').attributes('disabled')).toBeDefined()
  await rows(wrapper)[4]!.trigger('click'); await flushPromises()
  expect(button(wrapper, 'Restore as draft').attributes('disabled')).toBeUndefined()
  await wrapper.setProps({ busy: true })
  expect(button(wrapper, 'Restore as draft').attributes('disabled')).toBeDefined()
})

it('offers both downloads under More', async () => {
  const blob = new Blob(['x'])
  vi.mocked(downloadDocumentRevision).mockResolvedValue(blob)
  const created = vi.fn(() => 'blob:version'), names: string[] = []
  vi.stubGlobal('URL', Object.assign(class extends URL {}, { createObjectURL: created, revokeObjectURL: vi.fn() }))
  vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(function (this: HTMLAnchorElement) { names.push(this.download) })
  const wrapper = await mountDialog()
  await rows(wrapper)[4]!.trigger('click'); await flushPromises()
  expect(wrapper.text()).not.toContain('Download Typst')
  await button(wrapper, 'More').trigger('click'); await flushPromises()
  await button(wrapper, 'Download Typst').trigger('click'); await flushPromises()
  await button(wrapper, 'More').trigger('click'); await flushPromises()
  await button(wrapper, 'Download bundle').trigger('click'); await flushPromises()
  expect(vi.mocked(downloadDocumentRevision).mock.calls).toEqual([['post', '98', 'source'], ['post', '98', 'bundle']])
  expect(created).toHaveBeenCalledWith(blob)
  expect(names).toEqual(['article-98.typ', 'article-98.json'])
})

/** Sixty published versions, fifty to a page; the second page brings a draft the dialog ignores. */
function sixtyPublished() {
  const all = Array.from({ length: 60 }, (_, index) => published(60 - index))
  vi.mocked(getPostVersions).mockImplementation(async (_id, before) => ({ published: all.filter(item => before === undefined || item.version < before).slice(0, 50),
    drafts: before === undefined ? [draft(1), draft(2)] : [draft(9)], publishedTotal: 60 }))
}
/** IntersectionObserver stand-in: `show(element)` reports that element in view to whoever observes it. */
function observeIntersections() {
  const observers: { callback: IntersectionObserverCallback; targets: Set<Element> }[] = []
  vi.stubGlobal('IntersectionObserver', class {
    targets = new Set<Element>()
    constructor(callback: IntersectionObserverCallback) { observers.push({ callback, targets: this.targets }) }
    observe(target: Element) { this.targets.add(target) }
    unobserve(target: Element) { this.targets.delete(target) }
    disconnect() { this.targets.clear() }
  })
  return {
    observed: () => observers.flatMap(observer => [...observer.targets]),
    show(target: Element) { for (const observer of observers) if (observer.targets.has(target)) observer.callback([{ isIntersecting: true, target } as unknown as IntersectionObserverEntry], {} as IntersectionObserver) },
  }
}

it('loads older published versions when the last one scrolls into view', async () => {
  sixtyPublished()
  const view = observeIntersections()
  const wrapper = await mountDialog()
  expect(rows(wrapper)).toHaveLength(52)
  const fiftieth = rows(wrapper)[49]!.element
  expect(view.observed()).toEqual([fiftieth])
  view.show(fiftieth); view.show(fiftieth); await flushPromises()
  expect(vi.mocked(getPostVersions).mock.calls).toEqual([['post'], ['post', 11]])
  expect(rows(wrapper)).toHaveLength(62)
  expect(wrapper.findAll('nav .version-group').map(group => group.text())).toEqual(['Published', 'Drafts'])
  expect(view.observed()).toEqual([])
  expect(wrapper.emitted('restore')).toBeUndefined()
})

it('selecting the oldest loaded published version loads the next page before its label', async () => {
  sixtyPublished()
  const wrapper = await mountDialog()
  await rows(wrapper)[49]!.trigger('click'); await flushPromises()
  expect(vi.mocked(getPostVersions).mock.calls).toEqual([['post'], ['post', 11]])
  expect(wrapper.get('.version-compared').text()).toBe(`Compared with ${date(published(10).publishedAt)}`)
})

it('the Preview tab shows the themed page of the selected entry', async () => {
  const previews = fakePreviews()
  const wrapper = await mountDialog()
  await rows(wrapper)[4]!.trigger('click'); await flushPromises()
  expect(createDocumentPreview).not.toHaveBeenCalled()
  await wrapper.findAll('[role="tab"]').find(tab => tab.text() === 'Preview')!.trigger('click'); await flushPromises()
  expect(getRevisionDocument).toHaveBeenCalledExactlyOnceWith('post', '98')
  expect(previews).toHaveLength(1)
  const options = previews[0]!.options
  expect(options).toMatchObject({ space: 'blog', page: true })
  expect(options.target()).toEqual({ kind: 'post', postId: 'post' })
  expect((options.session as SourceSession).snapshot().document.body).toBe('Saved 98')
  expect(previews[0]!.setEnabled).toHaveBeenLastCalledWith(true)
  expect(wrapper.findComponent(PreviewFrame).props('preview')).toBeDefined()
  expect(wrapper.get('iframe').attributes('srcdoc')).toBe('A')
  expect(wrapper.get('iframe').attributes('title')).toBe('Saved article preview')
  await wrapper.findAll('[role="tab"]').find(tab => tab.text() === 'Changes')!.trigger('click'); await flushPromises()
  expect(previews[0]!.setEnabled).toHaveBeenLastCalledWith(false)
  await row(wrapper, 'Jon Ekberg').trigger('click'); await flushPromises()
  expect(previews[0]!.dispose).toHaveBeenCalledOnce()
  await wrapper.findAll('[role="tab"]').find(tab => tab.text() === 'Preview')!.trigger('click'); await flushPromises()
  expect(previews).toHaveLength(2)
  expect(getRevisionDocument).toHaveBeenLastCalledWith('post', '20')
  wrapper.unmount(); wrappers.splice(0)
  expect(previews[1]!.dispose).toHaveBeenCalledOnce()
})

it('a failed version source retries that version, not the list', async () => {
  const wrapper = await mountDialog()
  vi.mocked(getDraftSlotSource).mockRejectedValueOnce(new Error('Failed to fetch'))
  await rows(wrapper)[4]!.trigger('click'); await flushPromises()
  const alert = wrapper.get('[role="tabpanel"] [role="alert"]')
  expect(alert.text()).toContain('Versions could not be loaded.')
  expect(alert.text()).not.toContain('Failed to fetch')
  await alert.get('button').trigger('click'); await flushPromises()
  expect(getPostVersions).toHaveBeenCalledOnce()
  expect(vi.mocked(getDraftSlotSource).mock.calls).toEqual([['post', 1], ['post', 2], ['post', 2]])
  expect(rows(wrapper)[4]!.attributes('aria-current')).toBe('true')
  expect(wrapper.getComponent(SourceDiff).props('after')).toBe('Draft 2\nshared')
  expect(wrapper.find('[role="alert"]').exists()).toBe(false)
})

it('a failed preview document shows Preview failed with Retry', async () => {
  const previews = fakePreviews()
  const wrapper = await mountDialog()
  vi.mocked(getRevisionDocument).mockRejectedValueOnce(new Error('Failed to fetch'))
  await tab(wrapper, 'Preview').trigger('click'); await flushPromises()
  const panel = wrapper.get('[role="tabpanel"]')
  expect(panel.get('[role="alert"]').text()).toContain('Preview failed.')
  expect(panel.text()).not.toContain('Compiling preview')
  expect(wrapper.find('nav [role="alert"]').exists()).toBe(false)
  await panel.get('[role="alert"] button').trigger('click'); await flushPromises()
  expect(getRevisionDocument).toHaveBeenCalledTimes(2)
  expect(previews).toHaveLength(1)
  expect(wrapper.find('[role="alert"]').exists()).toBe(false)
  expect(wrapper.get('iframe').attributes('srcdoc')).toBe('A')
})

it('a failed download keeps the selection', async () => {
  vi.mocked(downloadDocumentRevision).mockRejectedValue(new Error('Export refused'))
  const wrapper = await mountDialog()
  await rows(wrapper)[4]!.trigger('click'); await flushPromises()
  await button(wrapper, 'More').trigger('click'); await flushPromises()
  await button(wrapper, 'Download Typst').trigger('click'); await flushPromises()
  expect(rows(wrapper)[4]!.attributes('aria-current')).toBe('true')
  expect(getPostVersions).toHaveBeenCalledOnce()
  expect(wrapper.get('[role="tabpanel"] [role="alert"]').text()).toBe('Export refused')
  expect(wrapper.getComponent(SourceDiff).props('after')).toBe('Draft 2\nshared')
  await rows(wrapper)[3]!.trigger('click'); await flushPromises()
  expect(wrapper.find('[role="alert"]').exists()).toBe(false)
})

it('a failed list says Versions could not be loaded', async () => {
  vi.mocked(getPostVersions).mockRejectedValueOnce(new Error('Failed to fetch'))
  const wrapper = await mountDialog()
  const nav = wrapper.get('nav')
  // The Retry button follows the message; the message itself does not say Retry again.
  expect(nav.get('[role="alert"]').text()).toBe('Versions could not be loaded. Retry')
  expect(wrapper.text()).not.toContain('No saved versions.')
  expect(wrapper.text()).not.toContain('Failed to fetch')
  await nav.get('[role="alert"] button').trigger('click'); await flushPromises()
  expect(getPostVersions).toHaveBeenCalledTimes(2)
  expect(rows(wrapper)).toHaveLength(6)
  expect(wrapper.find('[role="alert"]').exists()).toBe(false)
})

it('a source request that fails after the selection changed starts no preview', async () => {
  fakePreviews()
  const wrapper = await mountDialog()
  await tab(wrapper, 'Preview').trigger('click'); await flushPromises()
  const late = deferred<never>(), next = deferred<{ source: string; previousSource: string | null }>()
  vi.mocked(getDraftSlotSource).mockImplementationOnce(() => late.promise).mockImplementationOnce(() => next.promise)
  await rows(wrapper)[4]!.trigger('click')
  await rows(wrapper)[5]!.trigger('click')
  late.reject(new Error('Failed to fetch')); await flushPromises()
  next.resolve({ source: 'Draft 3', previousSource: null }); await flushPromises()
  expect(vi.mocked(getRevisionDocument).mock.calls).toEqual([['post', '99'], ['post', '97']])
  // A request that fails after the dialog closed asks for nothing either.
  const closing = deferred<never>()
  vi.mocked(getDraftSlotSource).mockImplementationOnce(() => closing.promise)
  await rows(wrapper)[4]!.trigger('click')
  wrapper.unmount(); wrappers.splice(0)
  closing.reject(new Error('Failed to fetch')); await flushPromises()
  expect(getRevisionDocument).toHaveBeenCalledTimes(2)
})

it('arrow keys move between Changes and Preview', async () => {
  fakePreviews()
  const wrapper = await mountDialog()
  expect(wrapper.get('[role="tablist"]').findAll('*').filter(item => item.attributes('role') !== 'tab')).toHaveLength(0)
  expect(wrapper.get('.version-compared').text()).toContain('Compared with')
  const changes = tab(wrapper, 'Changes'), previewTab = tab(wrapper, 'Preview')
  expect([changes.attributes('tabindex'), previewTab.attributes('tabindex')]).toEqual(['0', '-1'])
  ;(changes.element as HTMLElement).focus()
  await changes.trigger('keydown', { key: 'ArrowRight' }); await flushPromises()
  expect(previewTab.attributes('aria-selected')).toBe('true')
  expect(document.activeElement).toBe(previewTab.element)
  expect([changes.attributes('tabindex'), previewTab.attributes('tabindex')]).toEqual(['-1', '0'])
  await previewTab.trigger('keydown', { key: 'ArrowRight' }); await flushPromises()
  expect(changes.attributes('aria-selected')).toBe('true')
  expect(document.activeElement).toBe(changes.element)
  await changes.trigger('keydown', { key: 'ArrowLeft' }); await flushPromises()
  expect(previewTab.attributes('aria-selected')).toBe('true')
})

it('leaves arrow keys with a modifier to the browser', async () => {
  fakePreviews()
  const wrapper = await mountDialog()
  const changes = tab(wrapper, 'Changes')
  for (const modifier of ['altKey', 'ctrlKey', 'metaKey', 'shiftKey']) {
    for (const key of ['ArrowLeft', 'ArrowRight']) {
      const event = new KeyboardEvent('keydown', { key, [modifier]: true, bubbles: true, cancelable: true })
      changes.element.dispatchEvent(event); await flushPromises()
      expect(event.defaultPrevented, `${modifier} ${key}`).toBe(false)
      expect(changes.attributes('aria-selected'), `${modifier} ${key}`).toBe('true')
    }
  }
})

it('refuses to open without the post page gate', () => {
  vi.spyOn(console, 'warn').mockImplementation(() => {})
  expect(() => mount(ManagedVersionsDialog, { props: { postId: 'post', space: 'blog', schedule: null },
    global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })] } })).toThrow()
})
