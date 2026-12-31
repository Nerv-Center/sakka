import { mount } from '@vue/test-utils'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { nextTick } from 'vue'
import { createI18n } from 'vue-i18n'
import { createGenerator } from 'unocss'
import unoConfig from '../../../uno.config'
import en from '@/i18n/locales/en.json'
import DataTable from './DataTable.vue'

const row = { id: 'one', name: 'First' }
const props = {
  rows: [row], columns: [{ key: 'name', label: 'Name' }],
  keyFn: (value: unknown) => (value as typeof row).id,
}
const global = { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })] }
afterEach(() => vi.restoreAllMocks())

describe('DataTable expandable rows', () => {
  it('keeps selection independent of expansion and spans details across all columns', async () => {
    const w = mount(DataTable, {
      props: { ...props, selectable: true, expanded: new Set<string>() }, global,
      slots: { row: '<td>First</td>', details: '<p>Details</p>' },
    })
    const tableRow = w.get('[data-row-key="one"]')
    await tableRow.get('input').trigger('click')
    expect(w.emitted('toggleExpand')).toBeUndefined()
    await tableRow.get('input').trigger('change')
    expect(w.emitted('select')?.[0]).toEqual([row])
    await tableRow.trigger('click')
    expect(w.emitted('toggleExpand')?.[0]).toEqual([row])
    await w.setProps({ expanded: new Set(['one']) })
    expect(w.get('tbody tr + tr td').attributes('colspan')).toBe('2')
    expect(w.get('tbody tr + tr').text()).toBe('Details')
    w.unmount()
  })

  it('renders the same details on mobile without treating detail clicks as row clicks', async () => {
    vi.spyOn(window, 'matchMedia').mockReturnValue({
      matches: true, media: '', onchange: null,
      addEventListener: vi.fn(), removeEventListener: vi.fn(),
      addListener: vi.fn(), removeListener: vi.fn(), dispatchEvent: vi.fn(),
    })
    const w = mount(DataTable, {
      props: { ...props, expanded: new Set(['one']) }, global,
      slots: { card: '<p>First</p>', details: '<button>Detail action</button>' },
    })
    await nextTick()
    expect(w.find('table').exists()).toBe(false)
    expect(w.get('[data-row-key="one"]').text()).toContain('Detail action')
    await w.get('[data-row-key="one"] button').trigger('click')
    expect(w.emitted('toggleExpand')).toBeUndefined()
    w.unmount()
  })
})

it('allows a narrow containing panel to request cards independently of viewport width', async () => {
  const w = mount(DataTable, {
    props: { ...props, layout: 'cards' }, global,
    slots: { row: '<td>Table content</td>', card: '<p>Card content</p>' },
  })
  expect(w.find('table').exists()).toBe(false)
  expect(w.text()).toContain('Card content')
  await w.setProps({ layout: 'table' })
  expect(w.get('table').text()).toContain('Table content')
  w.unmount()
})

describe('DataTable mobile sorting', () => {
  it.each([['desc', 'asc'], ['asc', 'desc']] as const)(
    'lets a single sorted column change from %s to %s',
    async (direction, next) => {
      const wrapper = mount(DataTable, {
        props: { ...props, layout: 'cards', sort: { column: 'name', direction } }, global,
      })
      const select = wrapper.get<HTMLSelectElement>('select')
      expect(select.findAll('option').map(option => option.text())).toEqual(['Name ↑', 'Name ↓'])
      expect(select.element.value).toBe(direction)
      await select.setValue(next)
      expect(wrapper.emitted('sort')).toEqual([['name']])
      wrapper.unmount()
    },
  )

  it('keeps column choices when sorting is unset or when several columns can sort', async () => {
    const wrapper = mount(DataTable, { props: { ...props, layout: 'cards' }, global })
    expect(wrapper.findAll('option').map(option => option.text())).toEqual(['Name'])
    await wrapper.setProps({
      columns: [...props.columns, { key: 'id', label: 'ID' }],
      sort: { column: 'name', direction: 'asc' },
    })
    const select = wrapper.get<HTMLSelectElement>('select')
    expect(select.findAll('option').map(option => option.text())).toEqual(['Name ↑', 'ID'])
    await select.setValue('id')
    expect(wrapper.emitted('sort')).toEqual([['id']])
    wrapper.unmount()
  })
})

// happy-dom applies no UnoCSS, so these tests generate the CSS for the
// rendered table with the real config and load it into the document.
async function mountStyled() {
  const rows = [{ id: 'one' }, { id: 'two' }, { id: 'three' }]
  const w = mount(DataTable, {
    attachTo: document.body, global,
    props: {
      rows, keyFn: (value: unknown) => (value as { id: string }).id,
      columns: [{ key: 'name', label: 'Name' }, { key: 'level', label: 'Level', sortable: false }],
      selectable: true, expanded: new Set(['two']),
    },
    slots: { row: '<td>Name</td><td>Level</td>', details: '<p>Details</p>' },
  })
  const uno = await createGenerator(unoConfig)
  const { css } = await uno.generate(w.html())
  const style = document.createElement('style')
  style.textContent = css
  document.head.append(style)
  return { w, style, css }
}

describe('DataTable lines', () => {
  it('draws a 1px line under every header cell, the checkbox column included, and no other side', async () => {
    const { w, style } = await mountStyled()
    const cells = w.findAll('thead th').map(cell => getComputedStyle(cell.element))
    expect(cells).toHaveLength(3)
    for (const cell of cells) {
      expect([cell.borderBottomStyle, cell.borderBottomWidth]).toEqual(['solid', '1px'])
      expect([cell.borderTopStyle, cell.borderLeftStyle, cell.borderRightStyle]).not.toContain('solid')
    }
    w.unmount()
    style.remove()
  })

  it('draws a line above every body row after the first, detail rows included, and no other side', async () => {
    const { w, style } = await mountStyled()
    const rows = w.findAll('tbody tr').map(row => getComputedStyle(row.element))
    expect(rows).toHaveLength(4)
    expect(rows.map(row => row.borderTopStyle === 'solid')).toEqual([false, true, true, true])
    expect(rows.slice(1).map(row => row.borderTopWidth)).toEqual(['1px', '1px', '1px'])
    for (const row of rows)
      expect([row.borderBottomStyle, row.borderLeftStyle, row.borderRightStyle]).not.toContain('solid')
    w.unmount()
    style.remove()
  })
})

// A sortable label is a button, which Chromium gives its own font (13.333px at
// weight 400) and text-align: center. happy-dom has neither default and resolves
// no inherit keyword in font properties, so these tests read the declarations of
// the generated rules that match the label.
describe('DataTable header labels', () => {
  async function labelDeclarations() {
    const { w, style, css } = await mountStyled()
    const label = w.get('thead th[scope="col"] button').element
    const declarations = [...css.replace(/\/\*[\s\S]*?\*\//g, '').matchAll(/([^{}]+)\{([^}]*)\}/g)]
      .filter(([, selectors]) => (selectors ?? '').split(',').map(selector => selector.trim()).some(selector => !selector.startsWith('@') && label.matches(selector)))
      .flatMap(([, , body]) => (body ?? '').split(';').map(declaration => declaration.trim()))
    w.unmount()
    style.remove()
    return declarations
  }

  it('makes a sortable label take its size and weight from the header cell', async () => {
    const declarations = await labelDeclarations()
    const inherits = (property: string) =>
      declarations.includes('font:inherit') || declarations.includes(`${property}:inherit`)
    expect(['font-size', 'font-weight'].filter(property => !inherits(property))).toEqual([])
  })

  it('aligns a sortable label to the left like the header cell', async () => {
    expect(await labelDeclarations()).toContain('text-align:left')
  })
})

describe('DataTable sort bar on cards', () => {
  const cards = (columns: Array<{ key: string; label: string; sortable?: boolean }>, extra: Record<string, unknown> = {}) =>
    mount(DataTable, { props: { ...props, columns, layout: 'cards', ...extra }, global, slots: { card: '<p>Card</p>' } })

  it('draws no Sort by bar when no column can be sorted', () => {
    const w = cards([{ key: 'name', label: 'Name', sortable: false }])
    expect(w.find('select').exists()).toBe(false)
    expect(w.text()).not.toContain('Sort by')
  })

  it('draws the bar when a column can be sorted', () => {
    expect(cards([{ key: 'name', label: 'Name' }]).text()).toContain('Sort by')
  })

  it('keeps the bar for Select all when rows are selectable', () => {
    expect(cards([{ key: 'name', label: 'Name', sortable: false }], { selectable: true }).text()).toContain('Select all')
  })
})
