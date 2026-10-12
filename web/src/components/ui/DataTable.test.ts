import { mount } from '@vue/test-utils'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { nextTick } from 'vue'
import { createI18n } from 'vue-i18n'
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
