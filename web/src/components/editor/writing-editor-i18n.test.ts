import { afterEach, expect, it, vi } from 'vitest'
import { mount, type VueWrapper } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import { defineComponent, h, markRaw, ref, shallowRef } from 'vue'
import { Editor } from '@tiptap/core'
import { createSourceSession } from '../../editor/visual/source-session'
import { documentFixture } from '../../composables/visual-post/test-fixtures'
import { visualExtensions, type WritingViewLabels } from '../../editor/visual/tiptap-presentation'
import { testLabels } from '../../editor/visual/test-labels'
import ManagedWritingToolbar from './ManagedWritingToolbar.vue'
import WritingEditor from './WritingEditor.vue'
import TableImportDialog from './TableImportDialog.vue'

// Pseudo-locale: every value v becomes ⟦v⟧, so a string that bypasses the locale shows up unwrapped.
// The build compiles locale JSON to message ASTs; every message here is static text.
type Leaf = { body: { static: string }; loc: { source: string } }
vi.mock('@/i18n/locales/writing-editor.en.json', async importOriginal => {
  const wrap = (value: object): object => 'body' in value
    ? { ...value, body: { ...(value as Leaf).body, static: `⟦${(value as Leaf).body.static}⟧` } }
    : Object.fromEntries(Object.entries(value).map(([key, child]) => [key, wrap(child as object)]))
  const original = await importOriginal<{ default: object }>()
  return { default: wrap(original.default) }
})
vi.mock('../../composables/visual-post/projection', () => ({
  createDocumentProjection: () => ({ projection: shallowRef({ revision: 0, byteLength: 0, mode: 'source', nodes: [], diagnostics: [] }), error: ref(''), loading: ref(false), dispose() {} }),
}))

const surface = (name: string) => defineComponent({ name, inheritAttrs: false, emits: ['save', 'editRejected', 'rejected', 'selection'], setup(_, { expose }) {
  expose({ settled: async () => {}, composing: () => false, selection: () => undefined, restoreSelection: () => true, focus() {} })
  return () => h('div', { class: `${name}-stub` })
} })
const global = { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })], stubs: { VisualDocument: surface('VisualDocument'), ManagedSourceEditor: surface('ManagedSourceEditor') } }
const wrappers: VueWrapper[] = []
afterEach(() => { wrappers.splice(0).forEach(wrapper => wrapper.unmount()); document.body.innerHTML = '' })

/** Text nodes and the attributes a reader sees or hears; icons and glyphs marked aria-hidden are skipped. */
function visibleStrings(root: Element): string[] {
  const found: string[] = []
  const walk = (node: Node) => {
    if (node instanceof Element) {
      if (node.getAttribute('aria-hidden') === 'true') return
      for (const name of ['aria-label', 'title', 'placeholder']) found.push(node.getAttribute(name) ?? '')
    } else if (node.nodeType === Node.TEXT_NODE) found.push(node.textContent ?? '')
    node.childNodes.forEach(walk)
  }
  walk(root)
  return found.map(value => value.trim()).filter(Boolean)
}
function keep<T extends VueWrapper>(wrapper: T) { wrappers.push(wrapper); return wrapper }
const components: [string, () => Promise<Element>][] = [
  ['ManagedWritingToolbar', async () => {
    const wrapper = keep(mount(ManagedWritingToolbar, { props: { mode: 'visual' }, global, attachTo: document.body }))
    await wrapper.get('.text-button').trigger('click')
    return wrapper.element
  }],
  ['WritingEditor', async () => {
    const preview = markRaw({ state: ref({ status: 'idle' as const }), html: ref(''), compile() {}, setEnabled() {} })
    const wrapper = keep(mount(WritingEditor, { props: { session: createSourceSession(documentFixture('a')), preview }, global, attachTo: document.body }))
    wrapper.findComponent({ name: 'VisualDocument' }).vm.$emit('editRejected', { kind: 'rejected', code: 'limit' })
    await wrapper.vm.$nextTick()
    return wrapper.element
  }],
  ['TableImportDialog', async () => keep(mount(TableImportDialog, { props: { insertionError: '⟦x⟧' }, global, attachTo: document.body })).element],
]

it.each(components)('%s takes every visible string from the locale', async (_, mountIt) => {
  const strings = visibleStrings(await mountIt())
  expect(strings.length).toBeGreaterThan(3)
  expect(strings.filter(value => !/^⟦.*⟧$/.test(value))).toEqual([])
})

it('passes translated labels to the node views', () => {
  const labels = Object.fromEntries(Object.keys(testLabels).map(key => [key, `⟦${key}⟧`])) as WritingViewLabels
  const editor = new Editor({ element: document.body.appendChild(document.createElement('div')), extensions: visualExtensions({ labels }), content: '<div data-source-opaque></div>', injectCSS: false })
  try {
    const block = editor.view.dom.querySelector('.visual-opaque-block')!
    expect(block.querySelector('span')!.textContent).toBe('⟦source⟧')
    expect(block.querySelector('button')!.textContent).toBe('⟦editSource⟧')
  } finally { editor.destroy() }
})
