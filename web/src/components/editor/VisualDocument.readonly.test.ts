import { afterEach, describe, expect, it } from 'vitest'
import { config, flushPromises, mount, type VueWrapper } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import type { Editor } from '@tiptap/core'
import en from '@/i18n/locales/en.json'
import VisualDocument from './VisualDocument.vue'
import { createSourceSession } from '../../editor/visual/source-session'
import { documentFixture } from '../../composables/visual-post/test-fixtures'
import { bytes, prose, range } from '../../editor/visual/tiptap-adapter-test-support'
import type { EditorMediaOperations } from '../../editor/visual/editor-host'
import type { Projection } from '../../editor/visual/types'

config.global.plugins = [createI18n({ legacy: false, locale: 'en', messages: { en } })]
const wrappers: VueWrapper[] = []
afterEach(() => { for (const wrapper of wrappers.splice(0)) wrapper.unmount(); document.body.innerHTML = '' })

const media: EditorMediaOperations = { list: async () => [], resolve: async () => undefined, upload: () => new Promise(() => {}) }
/** What the page shows before the parser's first result: the whole body as Typst source. */
const unparsed = (body: string): Projection => ({ revision: 0, mode: 'source', byteLength: bytes(body), nodes: [], diagnostics: [] })

async function mounted(body: string, projection: Projection) {
  const session = createSourceSession(documentFixture(body))
  const wrapper = mount(VisualDocument, { props: { session, projection, preview: { status: 'idle' }, media }, attachTo: document.body })
  wrappers.push(wrapper)
  await flushPromises()
  const dom = wrapper.get('[role="textbox"]').element as HTMLElement
  return { wrapper, dom, session, editor: (dom as HTMLElement & { editor: Editor }).editor }
}

describe('the text box tells assistive technology whether it can be edited', () => {
  it('is read-only before the first parse and editable once the parse arrives', async () => {
    const { wrapper, dom, editor } = await mounted('Hello', unparsed('Hello'))
    expect(editor.isEditable).toBe(false)
    expect(dom.getAttribute('aria-readonly')).toBe('true')
    await wrapper.setProps({ projection: prose('Hello', 0) }); await flushPromises()
    expect(editor.isEditable).toBe(true)
    expect(dom.hasAttribute('aria-readonly')).toBe(false)
  })
  it('is editable when it opens on a parsed post', async () => {
    const { dom, editor } = await mounted('Hello', prose('Hello', 0))
    expect(editor.isEditable).toBe(true)
    expect(dom.hasAttribute('aria-readonly')).toBe(false)
  })
  it('is read-only while a change waits for its parse, and editable after it', async () => {
    const { wrapper, dom, editor, session } = await mounted('Hello', prose('Hello', 0))
    const result = session.transact({ baseRevision: 0, origin: 'source', edits: [{ range: range(5, 5), expected: '', insert: '!' }],
      selection: { anchor: 5, head: 5, affinity: 'after' }, historyGroup: 'external' })
    expect(result.kind).toBe('applied')
    expect(editor.isEditable).toBe(false)
    expect(dom.getAttribute('aria-readonly')).toBe('true')
    await wrapper.setProps({ projection: prose('Hello!', 1) }); await flushPromises()
    expect(editor.isEditable).toBe(true)
    expect(dom.hasAttribute('aria-readonly')).toBe(false)
  })
  it('stays read-only for a post that can only be edited as Typst source', async () => {
    const { wrapper, dom, editor } = await mounted('Hello', unparsed('Hello'))
    await wrapper.setProps({ projection: { ...unparsed('Hello'), revision: 0 } }); await flushPromises()
    expect(editor.isEditable).toBe(false)
    expect(dom.getAttribute('aria-readonly')).toBe('true')
  })
})
