import { testMedia } from '../../editor/visual/test-labels'
import { afterEach, expect, it, vi } from 'vitest'
import { config, flushPromises, mount, type VueWrapper } from '@vue/test-utils'
import { defineComponent, h, markRaw, ref, shallowRef } from 'vue'
import { createSourceSession } from '../../editor/visual/source-session'
import { documentFixture } from '../../composables/visual-post/test-fixtures'
import WritingEditor from './WritingEditor.vue'
import writingEditor from './WritingEditor.vue?raw'
import editorHost from '../../editor/visual/editor-host.ts?raw'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import { projectionFixture } from '../../editor/visual/test-projections'
import type { EditorMediaOperations } from '../../editor/visual/editor-host'
import type { Projection } from '../../editor/visual/types'
import InsertImageDialog from './InsertImageDialog.vue'
config.global.plugins = [createI18n({ legacy: false, locale: 'en', messages: { en } })]

const parsed = vi.hoisted(() => ({ projection: undefined as Projection | undefined }))
vi.mock('../../composables/visual-post/projection', () => ({
  createDocumentProjection: () => ({ projection: shallowRef(parsed.projection ?? { revision: 0, byteLength: 0, mode: 'source', nodes: [], diagnostics: [] }), failed: ref(false), loading: ref(false), dispose() {} }),
}))

// The writing surfaces are replaced by stubs that expose the calls the editor makes on them.
const surface = (name: string) => defineComponent({ name, inheritAttrs: false, emits: ['save', 'editRejected', 'rejected', 'selection'], setup(_, { expose }) {
  expose({ settled: async () => {}, composing: () => false, selection: () => undefined, restoreSelection: () => true, focus() {} })
  return () => h('div', { class: `${name}-stub` })
} })
const stubs = { VisualDocument: surface('VisualDocument'), ManagedSourceEditor: surface('ManagedSourceEditor') }
const wrappers: VueWrapper[] = []
afterEach(() => { parsed.projection = undefined; wrappers.splice(0).forEach(wrapper => wrapper.unmount()); document.body.innerHTML = '' })
function mountEditor(slots: Record<string, string> = {}, options: { body?: string; media?: EditorMediaOperations; visual?: boolean } = {}) {
  const preview = markRaw({ state: ref({ status: 'idle' as const }), html: ref(''), compile() {}, setEnabled() {} })
  const wrapper = mount(WritingEditor, { props: { session: createSourceSession(documentFixture(options.body ?? 'a')), preview, media: options.media ?? testMedia }, slots,
    global: { stubs: options.visual ? { ManagedSourceEditor: stubs.ManagedSourceEditor } : stubs }, attachTo: document.body })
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

const cat = { name: 'cat.png', url: '/media/cat.png', size: 2048, kind: 'image' as const }
/** Opens the writing view on the named parser fixture with `cat.png` in the library. */
async function openImageDialog(name: string, visual = true) {
  const { body, projection } = projectionFixture(name)
  parsed.projection = projection
  const media: EditorMediaOperations = { ...testMedia, list: async () => [cat] }
  const wrapper = mountEditor({}, { body, media, visual })
  await flushPromises()
  await wrapper.get('button[title="Image"]').trigger('click')
  await flushPromises()
  return { wrapper, body, session: wrapper.props('session') }
}
async function insertCat(wrapper: VueWrapper) {
  const dialog = wrapper.findComponent(InsertImageDialog)
  await dialog.get('.image-card').trigger('click')
  await dialog.findAll('button').find(button => button.text() === 'Insert')!.trigger('click')
  await flushPromises()
}

it.each([
  ['media-edit-remove', ['x.jpg']],
  ['media-video', []],
])('opens the image dialog with the images of %s', async (name, used) => {
  const { wrapper } = await openImageDialog(name, false)
  const dialog = wrapper.findComponent(InsertImageDialog)
  expect(dialog.props()).toMatchObject({ usedNames: used, title: 'Insert image', confirmLabel: 'Insert' })
  dialog.vm.$emit('close'); await flushPromises()
  expect(wrapper.findComponent(InsertImageDialog).exists()).toBe(false)
})

it('inserts the chosen image at the caret', async () => {
  const { wrapper, session } = await openImageDialog('media-insert-paragraph-label')
  await insertCat(wrapper)
  expect(wrapper.findComponent(InsertImageDialog).exists()).toBe(false)
  expect(session.snapshot().document.body).toBe('#import "sakka.typ": media\n\n#media("cat.png")\n\nText\n\n<l>\n\nBody')
  expect(wrapper.find('.editor-notice').exists()).toBe(false)
})

it('shows the editor notice when the image cannot go at the caret', async () => {
  const { wrapper, body, session } = await openImageDialog('media-insert-renamed-module')
  await insertCat(wrapper)
  expect(wrapper.findComponent(InsertImageDialog).exists()).toBe(false)
  expect(wrapper.get('.editor-notice').text()).toBe('This change needs Typst source. Open Typst to edit it.')
  expect(session.snapshot().document.body).toBe(body)
})

it('has no Image button in the Typst view', async () => {
  const wrapper = mountEditor()
  expect(wrapper.find('button[title="Image"]').exists()).toBe(true)
  await wrapper.findAll('button').find(button => button.text() === 'Show Typst')!.trigger('click')
  await flushPromises()
  expect(wrapper.find('button[title="Image"]').exists()).toBe(false)
})
