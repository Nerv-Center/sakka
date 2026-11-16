import { afterEach, expect, it, vi } from 'vitest'
import { flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import ManagedVersionsDialog from './ManagedVersionsDialog.vue'
import { documentFixture } from '../../composables/visual-post/test-fixtures'
import { getDocumentHistory, getDocumentRevision } from '../../api/post-documents'
vi.mock('../../api/post-documents', () => ({ getDocumentHistory: vi.fn(), getDocumentRevision: vi.fn(), getRevisionDocument: async (_id: string, revision: string) => documentFixture(`Saved ${revision}`) }))
afterEach(() => vi.clearAllMocks())
it('starts at the newest revision and loads the next bounded page from the existing Versions list', async () => {
  const entries = Array.from({ length: 55 }, (_, index) => ({ revision: String(55-index), createdAt: 100, createdBy: 7, sourceHash: 'hash', location: { space: 'blog', category: 'journal', slug: 'story' } }))
  vi.mocked(getDocumentHistory).mockImplementation(async (_id, before) => entries.filter(entry => !before || BigInt(entry.revision) < BigInt(before)).slice(0, 50))
  vi.mocked(getDocumentRevision).mockImplementation(async (_id, revision) => ({ ...entries.find(entry => entry.revision === revision)!, rawPost: `Exact source ${revision}` }))
  const wrapper = mount(ManagedVersionsDialog, { props: { postId: 'post', space: 'blog' }, global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })] }, attachTo: document.body })
  await flushPromises()
  expect(wrapper.get('[aria-label="Saved Typst source"]').text()).toBe('Exact source 55')
  const list = wrapper.get('nav[aria-label="Saved versions"]')
  expect(list.findAll('button')).toHaveLength(50)
  Object.defineProperties(list.element, { scrollHeight: { configurable: true, value: 1000 }, clientHeight: { configurable: true, value: 200 }, scrollTop: { configurable: true, value: 800 } })
  await list.trigger('scroll'); await list.trigger('scroll'); await flushPromises()
  expect(getDocumentHistory).toHaveBeenNthCalledWith(2, 'post', '6')
  expect(list.findAll('button')).toHaveLength(55)
  await list.findAll('button').at(-1)!.trigger('click'); await flushPromises()
  expect(wrapper.get('[aria-label="Saved Typst source"]').text()).toBe('Exact source 1')
  await list.trigger('scroll'); await flushPromises(); expect(getDocumentHistory).toHaveBeenCalledTimes(2)
  expect(wrapper.emitted('restore')).toBeUndefined(); wrapper.unmount()
})