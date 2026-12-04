import { Node, type Extensions } from '@tiptap/core'
import { Table, TableCell, TableHeader, TableRow } from '@tiptap/extension-table'
import type { Node as PMNode } from '@tiptap/pm/model'
import type { NodeView, ViewMutationRecord } from '@tiptap/pm/view'
import { parseClipboardTable, TABLE_LIMITS } from './clipboard'
import type { WritingViewLabels } from './tiptap-presentation'
import type { TableSnapshotV1 } from './document-types'
import type { TablePresentation, TableStyleValue } from './types'
import { isFileDrag } from './file-drag'

export type TableViewAction = 'row' | 'column' | 'removeRow' | 'removeColumn' | 'header' | 'delete' | 'source' | 'editSource' | 'refresh' | 'simple' | 'grid' | 'striped'
export type TableRefreshState = { status: 'loading' | 'error' | 'idle'; message?: string }
export type TableViewOptions = { tableAction?: (block: number, action: TableViewAction) => void; refreshState?: (id: string) => TableRefreshState | undefined; subscribeRefresh?: (listener: () => void) => () => void; labels: WritingViewLabels }
const attributes = () => ({ block: { default: 0 }, columns: { default: 1 }, rows: { default: 0 }, header: { default: false }, presentation: { default: [] }, bindingId: { default: null }, snapshot: { default: null }, resolution: { default: null }, structuralFresh: { default: true } })

/** Table nodes are a disposable projection. All control actions return to the source planner. */
export function tableExtensions(options: TableViewOptions): Extensions {
  const literal = Table.extend({
    addAttributes() { return { ...this.parent?.(), ...attributes() } },
    addKeyboardShortcuts() { return {} },
    addNodeView() { return ({ node }) => tableView(node, false, options) },
  }).configure({ resizable: false, allowTableNodeSelection: true })
  const synced = Node.create({ name: 'sourceTable', group: 'block', atom: true, isolating: true, selectable: true,
    addAttributes: attributes,
    parseHTML: () => [{ tag: 'div[data-source-table]' }],
    renderHTML: () => ['div', { 'data-source-table': '', contenteditable: 'false' }, options.labels.table],
    addNodeView: () => ({ node }) => tableView(node, true, options),
  })
  return [literal, TableRow, TableCell, TableHeader, synced]
}

function tableView(initial: PMNode, synced: boolean, options: TableViewOptions): NodeView {
  const labels = options.labels
  let node = initial, expanded = false
  const dom = document.createElement('section'); dom.className = 'visual-table'
  dom.setAttribute('aria-label', synced ? labels.syncedTable : labels.editableTable)
  if (synced) dom.contentEditable = 'false'
  const head = document.createElement('div'); head.className = 'visual-table-head'; head.contentEditable = 'false'
  const title = document.createElement('span'); title.textContent = synced ? labels.syncedTable : labels.table
  const actions = document.createElement('div'); actions.className = 'visual-table-actions'
  function button(label: string, action: () => void, aria = label, icon?: string) {
    const element = document.createElement('button'); element.type = 'button'; element.setAttribute('aria-label', aria)
    if (icon) {
      const mark = document.createElement('span'); mark.className = icon; mark.setAttribute('aria-hidden', 'true')
      element.append(mark, label)
    } else element.textContent = label
    element.addEventListener('mousedown', event => event.preventDefault())
    element.addEventListener('click', action)
    return element
  }
  const send = (action: TableViewAction) => options.tableAction?.(Number(node.attrs.block), action)
  if (synced) actions.append(button(labels.refresh, () => send('refresh')))
  const toggle = button(labels.tableOptions, () => { expanded = !expanded; visibility() }); actions.append(toggle)
  head.append(title, actions)
  const tools = document.createElement('div'); tools.className = 'visual-table-tools'; tools.contentEditable = 'false'
  let headerButton: HTMLButtonElement | undefined
  if (synced) tools.append(button(labels.tableSource, () => send('source')))
  else {
    tools.append(button(labels.addRow, () => send('row'), labels.addRowAria, 'i-carbon-add'), button(labels.addColumn, () => send('column'), labels.addColumnAria, 'i-carbon-add'))
    const more = document.createElement('div'); more.className = 'visual-table-more'
    const menu = document.createElement('div'); menu.className = 'visual-table-menu'; menu.hidden = true
    const moreButton = button('…', () => { menu.hidden = !menu.hidden; moreButton.setAttribute('aria-expanded', String(!menu.hidden)); if (!menu.hidden) menu.querySelector('button')?.focus() }, labels.moreTableActions)
    moreButton.setAttribute('aria-expanded', 'false')
    const close = (action: TableViewAction) => { menu.hidden = true; moreButton.setAttribute('aria-expanded', 'false'); send(action) }
    headerButton = button('', () => close('header'))
    menu.append(button(labels.removeRow, () => close('removeRow')), button(labels.removeColumn, () => close('removeColumn')), headerButton, button(labels.deleteTable, () => close('delete')))
    more.addEventListener('keydown', event => { if (event.key === 'Escape') { event.stopPropagation(); menu.hidden = true; moreButton.setAttribute('aria-expanded', 'false'); moreButton.focus() } })
    more.append(moreButton, menu); tools.append(more)
  }
  const label = document.createElement('label'); label.textContent = labels.style
  const select = document.createElement('select'); select.setAttribute('aria-label', synced ? labels.syncedTableStyle : labels.tableStyle)
  const unknown = document.createElement('option'); unknown.textContent = labels.style; unknown.value = ''; unknown.hidden = true; unknown.disabled = true; select.append(unknown)
  const presetLabels = { simple: labels.styleSimple, grid: labels.styleGrid, striped: labels.styleStriped }
  for (const preset of ['simple', 'grid', 'striped'] as const) {
    const option = document.createElement('option'); option.textContent = presetLabels[preset]; option.value = preset; select.append(option)
  }
  select.addEventListener('change', () => { if (['simple', 'grid', 'striped'].includes(select.value)) send(select.value as TableViewAction) })
  label.append(select); tools.append(label)
  const scroller = document.createElement('div'); scroller.className = 'visual-table-scroller'
  const grid = document.createElement('table'); grid.className = 'visual-data-table'; grid.setAttribute('aria-label', synced ? labels.syncedTableData : labels.editableTableData)
  if (synced) grid.setAttribute('aria-readonly', 'true')
  const tbody = document.createElement('tbody'); grid.append(tbody); scroller.append(grid)
  const foot = document.createElement('div'); foot.className = 'visual-table-foot'; foot.contentEditable = 'false'
  const count = document.createElement('span'), updated = document.createElement('span'); foot.append(count, updated)
  const error = document.createElement('div'); error.className = 'visual-table-error'; error.setAttribute('role', 'status'); error.contentEditable = 'false'; error.hidden = true
  const errorMessage = document.createElement('span'), editSource = button(labels.editSource, () => send('editSource'))
  error.append(errorMessage, editSource)
  const refreshError = document.createElement('div'); refreshError.className = 'visual-table-error'; refreshError.setAttribute('role', 'status'); refreshError.contentEditable = 'false'; refreshError.hidden = true
  const refreshMessage = document.createElement('span'), retry = button(labels.retry, () => send('refresh'))
  refreshError.append(refreshMessage, retry)
  dom.append(head, tools, scroller, foot, error, refreshError)
  function renderRefresh() {
    if (!synced) return
    const state = options.refreshState?.(String(node.attrs.bindingId)), refresh = actions.querySelector('button')!
    refresh.disabled = node.attrs.resolution !== 'linked' || state?.status === 'loading'
    refresh.textContent = state?.status === 'loading' ? labels.refreshing : labels.refresh
    dom.setAttribute('aria-busy', String(state?.status === 'loading'))
    refreshError.hidden = state?.status !== 'error'; refreshMessage.textContent = state?.message ?? ''
    retry.disabled = state?.status === 'loading'
  }
  const unsubscribeRefresh = options.subscribeRefresh?.(renderRefresh)
  dom.addEventListener('focusin', event => { if (event.target instanceof Element && event.target.closest('td,th')) { expanded = true; visibility() } })
  dom.addEventListener('mousedown', event => { if (event.target instanceof Element && event.target.closest('td,th')) { expanded = true; visibility() } })
  function visibility() { tools.hidden = !expanded; toggle.setAttribute('aria-expanded', String(expanded)) }
  function renderData() {
    for (const control of tools.querySelectorAll<HTMLButtonElement | HTMLSelectElement>('button,select')) control.disabled = !node.attrs.structuralFresh
    const presentation = node.attrs.presentation as Pick<TablePresentation, 'name' | 'value'>[]
    styleGrid(grid, presentation)
    const stroke = presentation.find(value => value.name === 'stroke')?.value.kind, fill = presentation.find(value => value.name === 'fill')?.value.kind
    select.value = fill === 'striped' && stroke === 'gridStroke' ? 'striped' : stroke === 'gridStroke' && (!fill || fill === 'none') ? 'grid' : (!stroke || stroke === 'none') && (!fill || fill === 'none') ? 'simple' : ''
    grid.style.minWidth = Math.max(360, Number(node.attrs.columns) * 120) + 'px'
    if (headerButton) { headerButton.textContent = node.attrs.header ? labels.removeHeaderRow : labels.addHeaderRow; headerButton.setAttribute('aria-label', headerButton.textContent) }
    if (!synced) { count.textContent = labels.tableSize(Number(node.attrs.rows), Number(node.attrs.columns)); return }
    const snapshot = node.attrs.snapshot as TableSnapshotV1 | null
    const refresh = actions.querySelector('button')!
    refresh.disabled = node.attrs.resolution !== 'linked'
    count.textContent = labels.dataFromSource; updated.textContent = snapshot ? labels.updatedAt + ' ' + labels.dateTime(snapshot.fetchedAt) : ''
    tbody.replaceChildren(); error.hidden = true
    if (!snapshot) { errorMessage.textContent = labels.tableUnavailable; error.hidden = false; return }
    if (!snapshot.csvUtf8) { count.textContent = labels.rowCount(0); return }
    const parsed = parseClipboardTable({ text: snapshot.csvUtf8 }, TABLE_LIMITS)
    if ('kind' in parsed || parsed.rows[0]?.length !== Number(node.attrs.columns)) { errorMessage.textContent = labels.tableFailed; error.hidden = false; return }
    for (const [row, cells] of parsed.rows.entries()) {
      const tr = document.createElement('tr')
      for (const cell of cells) {
        const td = document.createElement(node.attrs.header && !row ? 'th' : 'td')
        if (td.tagName === 'TH') td.setAttribute('scope', 'col')
        const content = document.createElement('p')
        content.textContent = cell.map(value => value.kind === 'text' ? value.text : '').join('')
        td.append(content); tr.append(td)
      }
      tbody.append(tr)
    }
  }
  function render() { renderData(); renderRefresh() }
  visibility(); render()
  return { dom, destroy: unsubscribeRefresh, ...(synced ? {} : { contentDOM: tbody }),
    update(next) { if (next.type !== node.type) return false; const changed = next.attrs !== node.attrs; node = next; if (changed) render(); return true },
    stopEvent: event => !isFileDrag(event) && event.target instanceof Element && (!!event.target.closest('button,select,option') || synced),
    ignoreMutation: (mutation: ViewMutationRecord) => mutation.type !== 'selection' && (synced || !tbody.contains(mutation.target)),
  }
}
function styleGrid(grid: HTMLTableElement, values: Pick<TablePresentation, 'name' | 'value'>[]) {
  grid.removeAttribute('style'); grid.dataset.style = values.find(value => value.name === 'fill')?.value.kind === 'striped' ? 'striped' : ''
  for (const item of values) {
    const value = item.value
    if (item.name === 'align' && value.kind === 'align') grid.style.setProperty('--table-align', value.value)
    if (item.name === 'inset' && value.kind === 'length') grid.style.setProperty('--table-inset', value.value + value.unit)
    if (item.name === 'fill' && value.kind !== 'striped') grid.style.setProperty('--table-fill', color(value))
    if (item.name === 'stroke') grid.style.setProperty('--table-stroke', value.kind === 'none' ? 'none' : value.kind === 'length' ? `${value.value}${value.unit} solid var(--admin-border)` : '1px solid var(--admin-border)')
  }
}
function color(value: TableStyleValue): string {
  if (value.kind === 'color') return value.value
  if (value.kind === 'luma') return `color-mix(in srgb, white ${value.value}%, black)`
  return 'transparent'
}
