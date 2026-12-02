import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { config, flushPromises, mount, type VueWrapper } from '@vue/test-utils'
import TableImportDialog from './TableImportDialog.vue'
import { dialogCall, fakeUseDialog } from '../../../test/fake-use-dialog'
import { TABLE_LIMITS } from '../../editor/visual/clipboard'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
config.global.plugins = [createI18n({ legacy: false, locale: 'en', messages: { en } })]
// Focus, Escape and focus return are mood-web's, tested there in real browsers.
const useDialog = vi.hoisted(() => vi.fn())
vi.mock('mood-web/vue', () => ({ useDialog }))
beforeEach(() => { useDialog.mockReset(); useDialog.mockImplementation(fakeUseDialog(vi.fn())) })
const mounted: VueWrapper[] = []
function fixture() { const wrapper = mount(TableImportDialog, { attachTo: document.body }); mounted.push(wrapper); return wrapper }
afterEach(() => { for (const wrapper of mounted.splice(0)) wrapper.unmount(); vi.restoreAllMocks() })
async function tab(wrapper: VueWrapper, name: string) { await wrapper.get(`button[data-tab="${name}"]`).trigger('click') }
async function file(wrapper: VueWrapper, value: Pick<File, 'name' | 'size' | 'arrayBuffer'>) {
  const input = wrapper.get('input[type="file"]')
  Object.defineProperty(input.element, 'files', { configurable: true, value: [value] }); await input.trigger('change')
}
describe('table import dialog', () => {
  it('creates the chosen rectangular table and header flag', async () => {
    const wrapper = fixture()
    await wrapper.get('input[aria-label="Rows"]').setValue('2')
    await wrapper.get('input[aria-label="Columns"]').setValue('4')
    await wrapper.get('form').trigger('submit')
    expect(wrapper.emitted('insert')?.[0]?.[0]).toEqual({ input: { header: true, rows: Array.from({ length: 2 }, () => Array.from({ length: 4 }, () => [])) } })
  })
  it('pastes bounded CSV values and rejects a shape error without an insert event', async () => {
    const wrapper = fixture(); await tab(wrapper, 'paste')
    await wrapper.get('textarea').setValue('0012,=SUM(A1)\n😀,2026-10-27')
    await wrapper.get('form').trigger('submit')
    expect(wrapper.emitted('insert')?.[0]?.[0]).toMatchObject({ input: { rows: [[[ { kind: 'text', text: '0012' } ], [ { kind: 'text', text: '=SUM(A1)' } ]], [[ { kind: 'text', text: '😀' } ], [ { kind: 'text', text: '2026-10-27' } ]]] } })
    await wrapper.get('textarea').setValue('a,b\nc')
    await wrapper.get('form').trigger('submit')
    expect(wrapper.get('[role="alert"]').text()).toContain('equal widths')
    expect(wrapper.emitted('insert')).toHaveLength(1)
  })
  it('retains allowed rich clipboard formatting and rejects merged cells', async () => {
    const wrapper = fixture(); await tab(wrapper, 'paste')
    const paste = (html: string) => {
      const event = new Event('paste', { bubbles: true, cancelable: true })
      Object.defineProperty(event, 'clipboardData', { value: { getData: (format: string) => format === 'text/html' ? html : 'Bold' } })
      wrapper.get('textarea').element.dispatchEvent(event)
    }
    paste('<table><tr><td><strong>Bold</strong></td></tr></table>'); await flushPromises()
    await wrapper.get('form').trigger('submit')
    expect(wrapper.emitted('insert')?.[0]?.[0]).toMatchObject({ input: { rows: [[[ { kind: 'strong', children: [{ kind: 'text', text: 'Bold' }] } ]]] } })
    paste('<table><tr><td colspan="2">Bad</td></tr></table>'); await flushPromises()
    expect(wrapper.get('[role="alert"]').text()).toContain('Merged')
    expect(wrapper.emitted('insert')).toHaveLength(1)
  })
  it('loads UTF-8 files with bounded data, shows loading/error and keeps import once provenance', async () => {
    const wrapper = fixture(); await tab(wrapper, 'import')
    let resolve!: (data: ArrayBuffer) => void
    const loaded = new Promise<ArrayBuffer>(done => { resolve = done })
    await file(wrapper, { name: 'departures.csv', size: 16, arrayBuffer: () => loaded })
    expect(wrapper.text()).toContain('Loading data')
    expect((wrapper.get('button[type="submit"]').element as HTMLButtonElement).disabled).toBe(true)
    resolve(new TextEncoder().encode('id,name\n0012,舟').buffer); await flushPromises()
    expect(wrapper.text()).toContain('2 rows, 2 columns')
    await wrapper.get('form').trigger('submit')
    expect(wrapper.emitted('insert')?.[0]?.[0]).toMatchObject({ provenance: { label: 'departures.csv', importedAt: expect.any(String) } })
    await file(wrapper, { name: 'large.csv', size: TABLE_LIMITS.maxInputBytes+1, arrayBuffer: vi.fn() })
    expect(wrapper.get('[role="alert"]').text()).toContain('1 MiB')
    await file(wrapper, { name: 'invalid.csv', size: 1, arrayBuffer: async () => new Uint8Array([0xff]).buffer })
    await flushPromises(); expect(wrapper.get('[role="alert"]').text()).toContain('UTF-8')
  })
  it('ignores an older file reply', async () => {
    const wrapper = fixture(); await tab(wrapper, 'import')
    let resolve!: (data: ArrayBuffer) => void
    await file(wrapper, { name: 'old.csv', size: 3, arrayBuffer: () => new Promise(done => { resolve = done }) })
    await file(wrapper, { name: 'new.csv', size: 3, arrayBuffer: async () => new TextEncoder().encode('new').buffer })
    await flushPromises(); resolve(new TextEncoder().encode('old').buffer); await flushPromises()
    await wrapper.get('form').trigger('submit')
    expect(wrapper.emitted('insert')?.[0]?.[0]).toMatchObject({ input: { rows: [[[ { text: 'new' } ]]] } })
  })
  it('names the table data when a pasted table has no rows', async () => {
    const wrapper = fixture(); await tab(wrapper, 'paste')
    const event = new Event('paste', { bubbles: true, cancelable: true })
    Object.defineProperty(event, 'clipboardData', { value: { getData: (type: string) => type === 'text/html' ? '<table></table>' : '' } })
    wrapper.get('textarea').element.dispatchEvent(event); await flushPromises()
    expect(wrapper.get('[role="alert"]').text()).toBe('Table data contains no rows.')
  })
  it('names the table data when the pasted data cannot be parsed', async () => {
    const wrapper = fixture(); await tab(wrapper, 'paste')
    const create = document.createElement.bind(document)
    vi.spyOn(document, 'createElement').mockImplementation((name: string, options?: ElementCreationOptions) => { if (name === 'template') throw new Error('parser failed'); return create(name, options) })
    const event = new Event('paste', { bubbles: true, cancelable: true })
    Object.defineProperty(event, 'clipboardData', { value: { getData: (type: string) => type === 'text/html' ? '<table><tr><td>a</td></tr></table>' : '' } })
    wrapper.get('textarea').element.dispatchEvent(event); await flushPromises()
    expect(wrapper.get('[role="alert"]').text()).toBe('Table data could not be parsed.')
  })
})
describe('table import dialog as a modal', () => {
  it('attaches mood-web to its <dialog>, closed by Escape but not the backdrop, focus on the first field', () => {
    const wrapper = fixture()
    const { target, options } = dialogCall(useDialog)
    expect(target.value).toBe(wrapper.get('dialog').element)
    expect(options()).toMatchObject({ dismissible: true, closeOnBackdrop: false, initialFocus: wrapper.get('input[aria-label="Rows"]').element })
  })
  it('closes from Escape, the close button and Cancel', async () => {
    const wrapper = fixture()
    dialogCall(useDialog).options().onRequestClose?.('escape')
    await wrapper.get('button[aria-label="Close insert table"]').trigger('click')
    await wrapper.findAll('button').find(button => button.text() === 'Cancel')!.trigger('click')
    expect(wrapper.emitted('close')).toHaveLength(3)
  })
  it('reports a close the browser made on its own, but not the close of unmounting', () => {
    const onClose = vi.fn()
    const wrapper = mount(TableImportDialog, { attachTo: document.body, props: { onClose } })
    dialogCall(useDialog).options().onClose?.('escape')
    expect(onClose).toHaveBeenCalledTimes(1)
    wrapper.unmount()
    expect(onClose).toHaveBeenCalledTimes(1)
  })
})
