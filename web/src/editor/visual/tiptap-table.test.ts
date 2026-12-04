import { config, flushPromises, mount } from '@vue/test-utils'
import VisualDocument from '../../components/editor/VisualDocument.vue'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { Editor } from '@tiptap/core'
import { TextSelection } from '@tiptap/pm/state'
import { attachVisualEditor } from './tiptap-adapter'
import { visualExtensions } from './tiptap-presentation'
import { testLabels, testMedia } from './test-labels'
import { tableFixture, tableSession, byteLength } from './table-test-fixtures'
import type { Projection, TableNode } from './types'
import type { TableBindingV1 } from './document-types'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
config.global.plugins = [createI18n({ legacy: false, locale: 'en', messages: { en } })]
const live: (() => void)[] = []
afterEach(() => { for (const stop of live.splice(0)) stop(); vi.useRealTimers() })
function fixture(f = tableFixture([['A', 'B'], ['C', 'D']], { header: true })) {
  const session = tableSession(f.body), rejected = vi.fn()
  let projection = f.projection
  const editor = new Editor({ element: document.body.appendChild(document.createElement('div')), extensions: visualExtensions({ labels: testLabels, media: testMedia }), content: '', injectCSS: false, enableInputRules: false, enablePasteRules: false })
  const bridge = attachVisualEditor(editor, session, () => projection, { onRejected: rejected })
  live.push(() => { const element = editor.options.element as HTMLElement; bridge.destroy(); editor.destroy(); element.remove() })
  return { editor, bridge, session, rejected, parse(next: Projection) { projection = next; bridge.updateProjection() } }
}
function position(editor: Editor, text: string) { let found = 0; editor.state.doc.descendants((node, at) => { if (node.isText && node.text === text) found = at }); return found }
function select(editor: Editor, from: number, to = from) { editor.view.dispatch(editor.state.tr.setSelection(TextSelection.create(editor.state.doc, from, to))) }
function paste(editor: Editor, text: string, html = '') {
  const event = new Event('paste', { bubbles: true, cancelable: true })
  Object.defineProperty(event, 'clipboardData', { value: { getData: (type: string) => type === 'text/html' ? html : text } })
  editor.view.dom.dispatchEvent(event)
}

describe('literal table editor pipeline', () => {
  it('presents proved header/cells and types successive escaped Unicode values before parsing', () => {
    const f = tableFixture([['A', 'B'], ['C', 'D']], { header: true }), { editor, bridge, session } = fixture(f)
    expect(editor.state.doc.firstChild?.type.name).toBe('table')
    expect(editor.view.dom.querySelectorAll('th')).toHaveLength(2)
    const at = position(editor, 'D') + 1; select(editor, at)
    for (const text of ['#', '😀', '*']) editor.view.dispatch(editor.state.tr.insertText(text))
    expect(session.snapshot().document.body).toBe(f.body.replace('[D]', '[D\\#😀\\*]'))
    expect(editor.getText()).toContain('D#😀*')
    expect(editor.state.selection.head).toBe(at + 4)
    expect(bridge.undo()).toBe(true)
    expect(session.snapshot().document.body).toBe(f.body)
    expect(bridge.redo()).toBe(true)
    expect(editor.getText()).toContain('D#😀*')
  })
  it('pastes an expanding rectangle through the real DOM event and keeps one source undo', () => {
    const f = tableFixture([['A', 'B'], ['C', 'D']], { header: true, style: true }), { editor, bridge, session } = fixture(f)
    select(editor, position(editor, 'D'))
    paste(editor, '0012\t2026-10-27\t=SUM(A1)\t#x\n😀\t[ok]\tleft\tright')
    expect(editor.state.doc.firstChild?.childCount).toBe(3)
    expect(editor.view.dom.querySelectorAll('tr')[0]?.children).toHaveLength(5)
    expect(editor.getText()).toContain('0012')
    expect(editor.getText()).toContain('=SUM(A1)')
    expect(session.snapshot().document.body).toContain('inset: 4pt')
    expect(bridge.undo()).toBe(true)
    expect(session.snapshot().document.body).toBe(f.body)
    expect(editor.state.doc.firstChild?.childCount).toBe(2)
    expect(bridge.redo()).toBe(true)
    expect(editor.state.doc.firstChild?.childCount).toBe(3)
  })
  it('undoes a paste back to its exact raw caret within the original cell', () => {
    const f = tableFixture([['word']]), { editor, bridge } = fixture(f)
    const at = position(editor, 'word')+2; select(editor, at)
    paste(editor, 'replacement')
    expect(bridge.undo()).toBe(true)
    expect(editor.state.selection.head).toBe(at)
    expect(bridge.selection()?.head).toBe(f.table.cells[0]!.contentRange.from+2)
  })
  it('connects the actual Vue row button to one source transaction', async () => {
    const f = tableFixture([['A'], ['B']]), session = tableSession(f.body)
    const wrapper = mount(VisualDocument, { props: { session, projection: f.projection, preview: { status: 'idle' }, media: testMedia }, attachTo: document.body })
    live.push(() => wrapper.unmount()); await flushPromises()
    const at = f.table.cells[1]!.contentRange.from
    expect(wrapper.vm.restoreSelection({ anchor: at, head: at, affinity: 'after' })).toBe(true)
    await wrapper.get('button[aria-label="Add row"]').trigger('click'); await flushPromises()
    expect(wrapper.findAll('tr')).toHaveLength(3)
    expect(session.snapshot().revision).toBe(1)
    expect(wrapper.vm.selection()?.head).toBe(session.snapshot().document.body.indexOf('[]')+1)
    expect(wrapper.vm.undo()).toBe(true)
    expect(session.snapshot().document.body).toBe(f.body)
  })
  it('labels the add row and add column buttons without a typed plus and with an add icon', async () => {
    const f = tableFixture([['A'], ['B']]), session = tableSession(f.body)
    const wrapper = mount(VisualDocument, { props: { session, projection: f.projection, preview: { status: 'idle' }, media: testMedia }, attachTo: document.body })
    live.push(() => wrapper.unmount()); await flushPromises()
    for (const name of ['Add row', 'Add column']) {
      const button = wrapper.get(`button[aria-label="${name}"]`)
      expect(button.text()).toBe(name)
      expect(button.get('span.i-carbon-add').attributes('aria-hidden')).toBe('true')
    }
  })

it('keeps rich paste, readonly source boundaries and local composition in a cell', async () => {
    vi.useFakeTimers()
    const { editor, bridge, session } = fixture()
    select(editor, position(editor, 'C'))
    paste(editor, '', '<table><tr><td><b>bold</b><em>word</em><a href="https://example.com">site</a><br>tail</td></tr></table>')
    expect(editor.view.dom.querySelector('strong')?.textContent).toBe('bold')
    expect(editor.view.dom.querySelector('a')?.getAttribute('href')).toBe('https://example.com')
    const at = position(editor, 'tail')+4; select(editor, at)
    editor.view.dom.dispatchEvent(new CompositionEvent('compositionstart', { bubbles: true }))
    const before = session.snapshot().document.body
    editor.view.dispatch(editor.state.tr.insertText('日本'))
    expect(session.snapshot().document.body).toBe(before)
    editor.view.dom.dispatchEvent(new CompositionEvent('compositionend', { bubbles: true }))
    await vi.advanceTimersByTimeAsync(55); await bridge.settled()
    expect(session.snapshot().document.body).toContain('tail日本')
  })
  it('keeps a caret after a parsed cell containing only a forced break', () => {
    const f = tableFixture([['#linebreak()']]), cell = f.table.cells[0]!
    cell.text = '\n'; cell.children = [{ kind: 'break', range: cell.contentRange }]
    const { editor, session } = fixture(f)
    select(editor, 5)
    editor.view.dispatch(editor.state.tr.insertText('after'))
    expect(session.snapshot().document.body).toContain('[#linebreak()after]')
  })
  it('rejects merged paste without changing source or the selected cell and uses Enter as a forced cell break', () => {
    const f = tableFixture([['AB']]), { editor, session, rejected } = fixture(f)
    const at = position(editor, 'AB')+1; select(editor, at)
    paste(editor, 'bad', '<table><tr><td colspan="2">bad</td></tr></table>')
    expect(session.snapshot().document.body).toBe(f.body)
    expect(editor.state.selection.head).toBe(at)
    editor.view.dom.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true }))
    expect(session.snapshot().document.body).toContain('[A#linebreak()B]')
    expect(editor.view.dom.querySelector('br')).not.toBeNull()
    expect(rejected).toHaveBeenCalledTimes(1)
  })
  it('routes row controls and Tab at the last cell through guarded source commands', () => {
    const f = tableFixture([['A', 'B']]), { editor, session, bridge } = fixture(f)
    select(editor, position(editor, 'B')+1)
    editor.view.dom.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', bubbles: true, cancelable: true }))
    expect(editor.state.doc.firstChild?.childCount).toBe(2)
    editor.view.dispatch(editor.state.tr.insertText('new'))
    expect(session.snapshot().document.body).toContain('[new], []')
    expect(bridge.undo()).toBe(true)
    expect(bridge.undo()).toBe(true)
    expect(session.snapshot().document.body).toBe(f.body)
  })
})

describe('table import editor pipeline', () => {
  it('merges adjacent literal leaves so boundary typing never waits for a parser reply', () => {
    const f = tableFixture([['unused']]); f.body = ''; f.projection = { revision: 0, mode: 'visual', byteLength: 0, diagnostics: [], nodes: [{ kind: 'editable', range: { from: 0, to: 0 }, text: '' }] }
    const { editor, bridge, session } = fixture(f)
    expect(bridge.importTable({ header: false, rows: [[[ { kind: 'text', text: 'a' }, { kind: 'text', text: 'b' } ]]] })).toBe(true)
    select(editor, position(editor, 'ab')+1)
    editor.view.dispatch(editor.state.tr.insertText('X')); editor.view.dispatch(editor.state.tr.insertText('Y'))
    expect(session.snapshot().document.body).toContain('[aXYb]')
    expect(editor.isEditable).toBe(true)
  })
  it('imports literal source and immediately edits its first cell with one import undo', () => {
    const f = tableFixture([['unused']]); f.body = ''; f.projection = { revision: 0, mode: 'visual', byteLength: 0, diagnostics: [], nodes: [{ kind: 'editable', range: { from: 0, to: 0 }, text: '' }] }
    const { editor, bridge, session } = fixture(f)
    expect(bridge.importTable({ header: true, rows: [[[ { kind: 'text', text: 'Heading' } ]], [[]]] })).toBe(true)
    expect(editor.view.dom.querySelector('th')?.textContent).toBe('Heading')
    select(editor, position(editor, 'Heading')+7)
    editor.view.dispatch(editor.state.tr.insertText('#'))
    expect(session.snapshot().document.body).toContain('[Heading\\#]')
    expect(bridge.undo()).toBe(true)
    expect(bridge.undo()).toBe(true)
    expect(session.snapshot().document.body).toBe('')
    expect(editor.isEditable).toBe(true)
  })
})

describe('exact synced table presentation', () => {
  it('renders only frozen binding CSV as readonly data and keeps it through missing-source state', () => {
    const bindingId = '00000000-0000-0000-0000-000000000001', body = `#table(columns: 2, ..csv("/sakka-data/${bindingId}.csv").flatten())`
    const columns = body.indexOf('2'), argsFrom = body.indexOf('(')+1
    const node: TableNode = { kind: 'editable', role: 'table', range: { from: 0, to: byteLength(body) }, text: '', capabilities: ['tableStyle'], table: { kind: 'synced', columns: 2, columnsRange: { from: columns, to: columns+1 }, argsRange: { from: argsFrom, to: byteLength(body)-1 }, trailingComma: false, presentation: [], trivia: [], bindingId, header: false, dataRange: { from: body.indexOf('..'), to: byteLength(body)-1 } } }
    const f = tableFixture([['A']]); f.body = body; f.node = node; f.projection = { revision: 0, mode: 'visual', byteLength: byteLength(body), nodes: [node], diagnostics: [] }
    const { editor, session, parse } = fixture(f)
    expect(editor.view.dom.textContent).toContain('Table data unavailable')
    const binding: TableBindingV1 = { version: 1, id: bindingId, connectionId: bindingId, connectionRevision: '1', resolution: 'unresolved', snapshot: { id: bindingId, csvUtf8: '0012,=SUM(A1)\n😀,tail\n', sha256: 'a'.repeat(64), fetchedAt: '2026-10-27T00:00:00Z' } }
    session.transact({ baseRevision: 0, origin: 'refresh', edits: [], envelope: { tableSources: [binding] }, selection: { anchor: 0, head: 0, affinity: 'after' }, historyGroup: 'snapshot' })
    parse({ ...f.projection, revision: 1 })
    expect(editor.view.dom.querySelector('[aria-readonly="true"]')?.textContent).toContain('0012')
    expect(editor.view.dom.textContent).toContain('=SUM(A1)')
    // The view stays editable for selecting or deleting the table; its data is an atom block, not text a key can change.
    expect(editor.isEditable).toBe(true)
    expect(editor.state.doc.child(0).type.spec.atom).toBe(true)
    expect(session.snapshot().document.body).toBe(body)
  })
  it('uses a direct source fallback when refreshed CSV width differs from the unchanged source columns', async () => {
    const bindingId = '00000000-0000-0000-0000-000000000001', path = `/sakka-data/${bindingId}.csv`
    const body = `#table(columns: 3, ..if csv("${path}").len() > 0 { (table.header(..csv("${path}").first()), ..csv("${path}").slice(1).flatten()) } else { () })`
    const node: TableNode = { kind: 'editable', role: 'table', range: { from: 0, to: byteLength(body) }, text: '', capabilities: ['tableStyle'], table: { kind: 'synced', columns: 3, columnsRange: { from: 16, to: 17 }, argsRange: { from: 7, to: body.length-1 }, trailingComma: false, presentation: [], trivia: [], bindingId, header: true, dataRange: { from: body.indexOf('..'), to: body.length-1 } } }
    const projection: Projection = { revision: 0, mode: 'visual', byteLength: byteLength(body), nodes: [node], diagnostics: [] }, session = tableSession(body)
    const binding = (csvUtf8: string): TableBindingV1 => ({ version: 1, id: bindingId, connectionId: bindingId, connectionRevision: '1', resolution: 'linked', snapshot: { id: bindingId, csvUtf8, sha256: 'a'.repeat(64), fetchedAt: '2026-10-27T00:00:00Z' } })
    const refresh = (csv: string) => session.transact({ baseRevision: session.snapshot().revision, origin: 'refresh', edits: [], envelope: { tableSources: [binding(csv)] }, selection: { anchor: 0, head: 0, affinity: 'after' }, historyGroup: `snapshot:${session.snapshot().revision}` })
    refresh('A,B,C\nx,y,z\n')
    const wrapper = mount(VisualDocument, { props: { session, projection: { ...projection, revision: 1 }, preview: { status: 'idle' }, media: testMedia }, attachTo: document.body })
    live.push(() => wrapper.unmount()); await flushPromises()
    expect(wrapper.findAll('th')).toHaveLength(3)
    await wrapper.get('button[aria-label="Refresh"]').trigger('click'); await flushPromises()
    expect(wrapper.emitted('requestRefresh')).toEqual([[bindingId]])
    refresh('A,B,C,D\nw,x,y,z\n'); await flushPromises()
    expect(session.snapshot().document.body).toBe(body)
    expect(wrapper.findAll('tr')).toHaveLength(0)
    expect(wrapper.text()).toContain('Table data could not be displayed.')
    await wrapper.get('button[aria-label="Edit source"]').trigger('click'); await flushPromises()
    expect(wrapper.emitted('requestSource')).toEqual([[node.range]])
    await wrapper.get('button[aria-label="Source"]').trigger('click'); await flushPromises()
    expect(wrapper.emitted('requestTableSource')).toEqual([[bindingId]])
    expect(wrapper.vm.undo()).toBe(true); await flushPromises()
    expect(wrapper.findAll('th')).toHaveLength(3)
    expect(session.snapshot().document.body).toBe(body)
  })
  it('shows a genuine empty frozen CSV as zero rows without claiming missing data', () => {
    const bindingId = '00000000-0000-0000-0000-000000000001', body = `#table(columns: 2, ..csv("/sakka-data/${bindingId}.csv").flatten())`
    const node: TableNode = { kind: 'editable', role: 'table', range: { from: 0, to: body.length }, text: '', capabilities: ['tableStyle'], table: { kind: 'synced', columns: 2, columnsRange: { from: 16, to: 17 }, argsRange: { from: 7, to: body.length-1 }, trailingComma: false, presentation: [], trivia: [], bindingId, header: false, dataRange: { from: body.indexOf('..'), to: body.length-1 } } }
    const f = tableFixture([['A']]); f.body = body; f.projection = { revision: 0, mode: 'visual', byteLength: body.length, nodes: [node], diagnostics: [] }
    const { editor, session, bridge, parse } = fixture(f)
    const binding: TableBindingV1 = { version: 1, id: bindingId, connectionId: bindingId, connectionRevision: '1', resolution: 'linked', snapshot: { id: bindingId, csvUtf8: '', sha256: 'a'.repeat(64), fetchedAt: '2026-10-27T00:00:00Z' } }
    session.transact({ baseRevision: 0, origin: 'refresh', edits: [], envelope: { tableSources: [binding] }, selection: { anchor: 0, head: 0, affinity: 'after' }, historyGroup: 'snapshot' }); parse({ ...f.projection, revision: 1 })
    expect(editor.view.dom.textContent).toContain('0 rows')
    expect(editor.view.dom.querySelector('.visual-table-error')?.hasAttribute('hidden')).toBe(true)
    expect(bridge.table({ kind: 'style', preset: 'grid' }, 0)).toBe(true)
    expect(session.snapshot().document.body).toContain('stroke: 0.5pt + luma(78%)')
    expect(editor.isEditable).toBe(true)
    expect(editor.state.doc.child(0).type.spec.atom).toBe(true)
    expect(bridge.undo()).toBe(true)
    expect(session.snapshot().document.body).toBe(body)
    expect(session.snapshot().document.tableSources).toEqual([binding])
  })

})

it('inserts a visual table at its mapped paragraph caret while retaining every surrounding source byte', () => {
  const f = tableFixture([['unused']]), first = 'Before middle after', tail = '\r\n\r\n#opaque[keep\rbytes]\n\nTail'
  f.body = first + tail
  const opaqueEnd = byteLength(f.body) - 4
  f.projection = { revision: 0, mode: 'visual', canAppendTable: true, tableInsertionEnd: byteLength(f.body), byteLength: byteLength(f.body), diagnostics: [],
    nodes: [{ kind: 'editable', range: { from: 0, to: first.length }, text: first },
      { kind: 'opaque', range: { from: first.length, to: opaqueEnd }, reason: 'unsupported_syntax' },
      { kind: 'editable', range: { from: opaqueEnd, to: byteLength(f.body) }, text: 'Tail' }] }
  const { editor, bridge, session } = fixture(f)
  select(editor, position(editor, first) + 7)
  expect(bridge.importTable({ header: false, rows: [[[{ kind: 'text', text: 'Cell' }]]] })).toBe(true)
  const after = session.snapshot().document.body
  expect(after).toMatch(/^Before \r\n\r\n#table\(/)
  expect(after.endsWith('\r\n\r\nmiddle after' + tail)).toBe(true)
  select(editor, position(editor, 'Cell') + 4); editor.view.dispatch(editor.state.tr.insertText('X'))
  expect(session.snapshot().document.body).toContain('[CellX]')
  expect(bridge.undo()).toBe(true); expect(bridge.undo()).toBe(true)
  expect(session.snapshot().document.body).toBe(f.body)
})
describe('table size labels', () => {
  it('uses the singular for one row or one column', () => {
    expect(testLabels.tableSize(1, 1)).toBe('1 row, 1 column')
    expect(testLabels.tableSize(2, 3)).toBe('2 rows, 3 columns')
    expect(testLabels.rowCount(0)).toBe('0 rows')
  })
})
