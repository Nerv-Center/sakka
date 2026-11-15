import { testMedia } from '../../editor/visual/test-labels'
import { afterEach, expect, it, vi } from 'vitest'
import { config, mount, type VueWrapper } from '@vue/test-utils'
import { defineComponent, h, markRaw, ref, shallowRef } from 'vue'
import { createSourceSession } from '../../editor/visual/source-session'
import { documentFixture } from '../../composables/visual-post/test-fixtures'
import WritingEditor from './WritingEditor.vue'
import writingEditor from './WritingEditor.vue?raw'
import editorHost from '../../editor/visual/editor-host.ts?raw'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
config.global.plugins = [createI18n({ legacy: false, locale: 'en', messages: { en } })]

vi.mock('../../composables/visual-post/projection', () => ({
  createDocumentProjection: () => ({ projection: shallowRef({ revision: 0, byteLength: 0, mode: 'source', nodes: [], diagnostics: [] }), failed: ref(false), loading: ref(false), dispose() {} }),
}))

// The writing surfaces are replaced by stubs that expose the calls the editor makes on them.
const surface = (name: string) => defineComponent({ name, inheritAttrs: false, emits: ['save', 'editRejected', 'rejected', 'selection'], setup(_, { expose }) {
  expose({ settled: async () => {}, composing: () => false, selection: () => undefined, restoreSelection: () => true, focus() {} })
  return () => h('div', { class: `${name}-stub` })
} })
const stubs = { VisualDocument: surface('VisualDocument'), ManagedSourceEditor: surface('ManagedSourceEditor') }
const wrappers: VueWrapper[] = []
afterEach(() => { wrappers.splice(0).forEach(wrapper => wrapper.unmount()) })
function mountEditor(slots: Record<string, string> = {}) {
  const preview = markRaw({ state: ref({ status: 'idle' as const }), html: ref(''), compile() {}, setEnabled() {} })
  const wrapper = mount(WritingEditor, { props: { session: createSourceSession(documentFixture('a')), preview, media: testMedia }, slots, global: { stubs } })
  wrappers.push(wrapper)
  return wrapper
}

it('re-emits save from the Typst view', async () => {
  const wrapper = mountEditor()
  wrapper.findComponent({ name: 'ManagedSourceEditor' }).vm.$emit('save')
  expect(wrapper.emitted('save')!.length).toBe(1)
})

it.each([
  ['refusal for a rejected edit', 'unsupported_edit', 'This change needs Typst source. Open Typst to edit it.'],
  ['limit message for an edit over the limit', 'limit', 'This edit exceeds the document limit.'],
])('shows the %s', async (_, code, message) => {
  const wrapper = mountEditor()
  wrapper.findComponent({ name: 'VisualDocument' }).vm.$emit('editRejected', { kind: 'rejected', code })
  await wrapper.vm.$nextTick()
  const status = wrapper.findAll('[role="status"]')
  expect(status).toHaveLength(1)
  expect(status[0]!.text()).toBe(message)
})

it('renders the head and notices slots', () => {
  const wrapper = mountEditor({ head: '<h1 class="head-slot">Title</h1>', notices: '<p class="notice-slot">Saved</p>' })
  const head = wrapper.find('.head-slot').element, notice = wrapper.find('.notice-slot').element
  const toolbar = wrapper.find('[aria-label="Article toolbar"]').element, body = wrapper.find('.VisualDocument-stub').element
  expect(head.closest('article')).toBe(body.closest('article'))
  expect(head.compareDocumentPosition(body) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy()
  expect(toolbar.compareDocumentPosition(notice) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy()
  expect(notice.compareDocumentPosition(head) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy()
})

it('imports no blog data layer', () => {
  for (const source of [writingEditor, editorHost])
    expect(source).not.toMatch(/category|slug|schedule|cover|licen[cs]e|sticky|PostDocumentState|api\/post-documents|api\/client/)
})
